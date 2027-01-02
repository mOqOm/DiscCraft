//! M6.1708: projects put together at random (the titles, slideshows, playlists, chapter playlists, menus and links of
//! the navigation tests' projects, with sound, subtitles, the menus' and slideshows' sound, a Blu-ray's pop-up menus
//! and empty timelines, and now and then a file gone, a file that is not what its name says, a chapter past the end or
//! a disc too small; M6.1720: and now and then the shapes of [`shaped`]: a rate of a video's own kept constant, PCM
//! sounds, video of other formats, a video at 4:3 and 16:9, a dual-layer disc, clips joined and trimmed, HD video kept
//! as it is or converted at a constant rate) for a DVD (NTSC, PAL) and a Blu-ray (SD, HD), made of DiscCraft's own
//! video (of noise, which takes the whole rate it is converted at), tone, picture and cues (no ffmpeg): the check and
//! the estimate (the one the window and the CLI show) do not panic, and say the same of the same project and of it
//! saved and opened again (the check in another order there); a project the check finds no error in builds (a build
//! that stops was told of by an error of the check); and the disc image is as large as the estimate says: larger by
//! [`OVER`] bytes at most, smaller by what the video converted at the estimate's rate may leave of it (noise takes all
//! of it; slides, and video made larger for an HD Blu-ray, take less), by the menus (counted as with photos), by the
//! buffers of clips at a constant rate ([`constant_buffers`]) and by [`under`] bytes (the discs are small: a share of
//! their size would let little through). The gate tries the seeds of [`GATE_SEEDS`]; `DISCCRAFT_CHECKED_FIRST` (1 by
//! default) and `DISCCRAFT_CHECKED_SEEDS` (4) try so many from that one on instead; `DISCCRAFT_CHECKED_SIZES=1` prints
//! what each came to.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../../dvd/tests/all/navigation_model/mod.rs"]
#[allow(dead_code)] // The model of the viewer, which the navigation tests play.
mod navigation_model;

use disccraft_build::{BuildOptions, OutputKind, build_with_progress};
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, FrameRate};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_project::{
    AssetId, AudioTrack, BEST_QUALITY, BdCodec, BdVideo, BlurayTranscode, Capacity, ClipTrim,
    DiscKind, Link, Problem, Project, Severity, SubtitleTrack, Tick, TimelineId, TranscodeMode,
    VideoStandard,
};
use disccraft_test_support::{TempDir, made, pictures};
use navigation_model::{Dice, described, random_project};
use std::cell::OnceCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// How much larger than the estimate the disc image may be, bytes. M6.1720: none (of the projects of seeds 1 to 1000, with
/// [`shaped`]'s, none was larger: the closest was 32,563 bytes smaller, seed 710). (It had been 512 KiB, when seed 341 came
/// out 194,429 bytes larger, M6.1708, and 45,529 after M6.1712: video converted at a constant rate.)
const OVER: u64 = 0;

/// How much smaller than the estimate the disc image of `project` may be besides what the video converted at the
/// estimate's rate may leave of it, the menus (counted as still menus with photos) and the buffers of clips at a constant
/// rate ([`constant_buffers`]), bytes. M6.1720: of seeds 1 to 1000, at most 477,086 of a DVD (seed 276: NTSC, a rate of its
/// own kept constant), 489,362 of a Blu-ray in SD (seed 862: PAL, NTSC video converted at a constant rate of its own as the
/// other TV system's titles are, joined to itself) and 885,364 of one in HD (seed 47: 1080i59.94, an SD video's MPEG-2
/// joined to itself four times at a constant rate): 180,117 of a Blu-ray in SD without such video (seed 54). (It had been
/// 1.5 MiB, when a PAL SD Blu-ray of NTSC video counted none of it as converted, M6.1712.)
fn under(project: &Project) -> u64 {
    match project.settings.kind {
        DiscKind::BluRay if project.settings.bd_video.hd().is_some() => 5 << 18,
        _ => 640 << 10,
    }
}

/// M6.1720: what the estimate counts of a clip converted at a rate of its own kept constant beyond what it takes, at most,
/// bytes: the decoder's buffer, which such a conversion may fill as it starts (the estimate counts it whole; of these videos
/// of noise, 86 to 183 kB of MPEG-2's in SD were filled, 0.79 to 1.10 MB of HD).
const SD_BUFFER: u64 = 1_835_008 / 8;
const HD_BUFFER: u64 = 9_781_248 / 8;

/// Two subtitles in the first seconds of the video.
const CUES: &str =
    "1\n00:00:00,500 --> 00:00:02,000\nFirst\n\n2\n00:00:03,000 --> 00:00:05,000\nSecond\n";

/// The files the projects are made of.
struct Files {
    dir: PathBuf,
    video: PathBuf,
    slide: PathBuf,
    tone: PathBuf,
    cues: PathBuf,
    /// Not a sound, by its name a WAV.
    broken: PathBuf,
    /// M6.1720: 6 s of PAL MPEG-2: video of another standard than the first.
    pal: PathBuf,
    /// M6.1720: HD video an HD Blu-ray at 720p59.94 keeps as it is, in MPEG-2 and in H.264 ([`Files::hd`]), made the first
    /// time a project asks for it.
    hd: OnceCell<(PathBuf, PathBuf)>,
}

impl Files {
    /// 6 s of NTSC MPEG-2 and of PAL, a picture, 20 s of a tone and two subtitles, written to `dir`.
    fn write(dir: &Path) -> Self {
        let files = Self {
            dir: dir.to_path_buf(),
            video: dir.join("clip.m2v"),
            slide: dir.join("slide.png"),
            tone: dir.join("tone.wav"),
            cues: dir.join("cues.srt"),
            broken: dir.join("broken.wav"),
            pal: dir.join("pal.m2v"),
            hd: OnceCell::new(),
        };
        std::fs::write(&files.broken, b"RIFF\x10\0\0\0WAVEnot a sound").unwrap();
        std::fs::write(&files.video, noise(&Noise::SD)).unwrap();
        std::fs::write(&files.pal, noise(&Noise::PAL)).unwrap();
        std::fs::write(&files.slide, pictures::stored_png(720, 480, [40, 90, 160])).unwrap();
        made::tone(&files.tone).unwrap();
        std::fs::write(&files.cues, CUES).unwrap();
        files
    }

    /// 3 s of 720p59.94 noise in MPEG-2 (`hd.m2v`), and the same in H.264 as a Blu-ray's clip (`hd.m2ts`: of a build of
    /// an HD Blu-ray at 720p59.94 that converts it, as a camcorder's or another disc's video comes): both go on an HD
    /// Blu-ray of that format as they are.
    fn hd(&self) -> (&Path, &Path) {
        let (mpeg2, h264) = self.hd.get_or_init(|| {
            let mpeg2 = self.dir.join("hd.m2v");
            std::fs::write(&mpeg2, noise(&Noise::HD)).unwrap();
            let mut project = Project::default();
            project.settings.kind = DiscKind::BluRay;
            project.settings.bd_video = BdVideo::Hd720p59;
            let video = project.add_asset(&mpeg2).unwrap();
            let found = project.assets.get_mut(&video).unwrap();
            found.bluray_codec = Some(BdCodec::H264);
            found.bluray_transcode = Some(BlurayTranscode {
                kbps: 12_000,
                max_kbps: 18_000,
                preset: String::new(),
                quality: BEST_QUALITY,
                mode: TranscodeMode::Vbr,
            });
            let _ = project.add_timeline(video, None).unwrap();
            let folder = self.dir.join("hd-made");
            let options = BuildOptions {
                output: OutputKind::Folder,
                path: folder.clone(),
                cache: Some(self.dir.join("hd-cache")),
                audio_language: None,
                project_cache: None,
            };
            build_with_progress(&project, &options, &mut |_, _| {}).unwrap();
            let clip = std::fs::read_dir(folder.join("BDMV").join("STREAM"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .max_by_key(|path| std::fs::metadata(path).unwrap().len())
                .unwrap();
            let h264 = self.dir.join("hd.m2ts");
            std::fs::copy(&clip, &h264).unwrap();
            let _ = std::fs::remove_dir_all(&folder);
            let _ = std::fs::remove_dir_all(self.dir.join("hd-cache"));
            (mpeg2, h264)
        });
        (mpeg2, h264)
    }
}

/// A clip of noise: its encoder's settings, its pictures' size and count, and its rate when it is progressive (else it is
/// interlaced, the top field first).
pub(super) struct Noise {
    config: EncoderConfig,
    size: (u16, u16),
    frames: u32,
    progressive: Option<FrameRate>,
}

impl Noise {
    /// 6 s as a DVD takes it (MP@ML, NTSC, 720 × 480, 4:3, closed GOPs of 15 pictures, 6 Mb/s).
    pub(super) const SD: Self = Self {
        config: EncoderConfig {
            standard: Standard::Ntsc,
            gop_size: 15,
            bitrate: 6_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        },
        size: (720, 480),
        frames: made::VIDEO_FRAMES,
        progressive: None,
    };
    /// The same in PAL (720 × 576, 25 pictures a second, GOPs of 12).
    const PAL: Self = Self {
        config: EncoderConfig {
            standard: Standard::Pal,
            gop_size: 12,
            bitrate: 6_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        },
        size: (720, 576),
        frames: 150,
        progressive: None,
    };
    /// 3 s of 720p59.94 (MP@HL, 1280 × 720, GOPs of 30, 12 Mb/s).
    pub(super) const HD: Self = Self {
        config: EncoderConfig {
            standard: Standard::Ntsc,
            gop_size: 30,
            bitrate: 12_000_000,
            max_bitrate: 18_000_000,
            wide: true,
            format: Format::Hd720,
            pulldown: false,
        },
        size: (1280, 720),
        frames: 180,
        progressive: Some(FrameRate::Fps59_94),
    };
}

/// `clip` in MPEG-2, each picture other than the one before: it takes the whole rate a build converts it at.
pub(super) fn noise(clip: &Noise) -> Vec<u8> {
    let mut encoder = Encoder::new(clip.config.clone()).unwrap();
    match clip.progressive {
        Some(rate) => encoder.set_progressive(rate).unwrap(),
        None => encoder.set_interlaced(true),
    }
    // 16 pictures of noise, shown in turn (a sample at a time is slow in a test built without optimisation).
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let mut plane = |samples: usize| -> Vec<u8> {
        let mut plane = Vec::with_capacity(samples);
        while plane.len() < samples {
            let _ = dice.below(2);
            plane.extend_from_slice(&dice.0.to_le_bytes());
        }
        plane.truncate(samples);
        // (Within the range of video, 16 to 235.)
        plane
            .iter_mut()
            .for_each(|sample| *sample = 16 + *sample % 220);
        plane
    };
    let (width, height) = clip.size;
    let luma = usize::from(width) * usize::from(height);
    let pictures: Vec<Frame420> = (0..16)
        .map(|_| Frame420 {
            width,
            height,
            y: plane(luma),
            cb: plane(luma / 4),
            cr: plane(luma / 4),
        })
        .collect();
    let mut video = Vec::new();
    for at in 0..clip.frames {
        let picture = &pictures[usize::try_from(at).unwrap() % pictures.len()];
        video.extend(encoder.encode_frame(picture).unwrap());
    }
    video.extend(encoder.finish());
    video
}

/// The disc a seed's project is for: a DVD (NTSC, PAL), an SD Blu-ray and an HD one in turn.
fn disc_of(seed: u64, dice: &mut Dice) -> (DiscKind, VideoStandard, BdVideo) {
    let standard = |pal| {
        if pal {
            VideoStandard::Pal
        } else {
            VideoStandard::Ntsc
        }
    };
    match seed % 4 {
        0 => (DiscKind::Dvd, VideoStandard::Ntsc, BdVideo::Sd),
        1 => (DiscKind::Dvd, VideoStandard::Pal, BdVideo::Sd),
        2 => (DiscKind::BluRay, standard(dice.one_in(2)), BdVideo::Sd),
        _ => {
            let hd = [
                BdVideo::Hd720p59,
                BdVideo::Hd720p50,
                BdVideo::Hd1080i59,
                BdVideo::Hd1080i50,
                BdVideo::Hd1080p23,
            ][dice.below(5)];
            let pal = matches!(hd, BdVideo::Hd720p50 | BdVideo::Hd1080i50);
            (DiscKind::BluRay, standard(pal), hd)
        }
    }
}

/// The project of `seed`, and the troubles put in it ([`troubled`]) and the shapes ([`shaped`]).
fn project_of(files: &Files, seed: u64) -> (Project, Vec<&'static str>) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut extra = Dice(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
    let (kind, standard, bd_video) = disc_of(seed, &mut extra);
    // A chapter every 60 pictures of the NTSC video.
    let step = Tick(508_540_032_000);
    let mut project = random_project(kind, (&files.video, &files.slide), step, &mut dice);
    project.settings.standard = standard;
    project.settings.bd_video = bd_video;
    let tone = project.add_asset(&files.tone).unwrap();
    let cues = project.add_asset(&files.cues).unwrap();
    let menus: Vec<_> = project.menus.keys().copied().collect();
    let timelines: Vec<_> = project.timelines.keys().copied().collect();
    for id in timelines {
        let pop_up = (kind == DiscKind::BluRay && !menus.is_empty() && extra.one_in(3))
            .then(|| menus[extra.below(menus.len())]);
        let timeline = project.timeline_mut(id).unwrap();
        if extra.one_in(2) {
            let mut track = AudioTrack::of(tone);
            track.language = "en".to_owned();
            timeline.audio.push(track);
        }
        if extra.one_in(4) {
            let mut track = AudioTrack::of(tone);
            track.language = "ja".to_owned();
            track.start = 30;
            timeline.audio.push(track);
        }
        if extra.one_in(8) {
            timeline.audio.push(AudioTrack::empty());
        }
        if extra.one_in(3) {
            timeline.subtitles.push(SubtitleTrack {
                asset: cues,
                stream: 0,
                language: "en".to_owned(),
                group: 0,
                spans: Vec::new(),
            });
        }
        if let Some(menu) = pop_up {
            timeline.popup_menu = Link::Menu {
                id: menu,
                button: None,
            };
        }
    }
    for id in menus {
        if extra.one_in(3) {
            project.menu_mut(id).unwrap().audio = Some(tone);
        }
    }
    let slideshows: Vec<_> = project.slideshows.keys().copied().collect();
    for id in slideshows {
        if extra.one_in(3) {
            let _ = project.add_slideshow_audio(id, tone).unwrap();
        }
    }
    if extra.one_in(3) {
        let _ = project.add_empty_timeline(None).unwrap();
    }
    let mut troubles = troubled(&mut project, files, seed);
    troubles.extend(shaped(&mut project, files, seed));
    (project, troubles)
}

/// Now and then (by dice of their own, so that the rest of the project of a seed stays as it is): a sound whose file is
/// gone, a sound whose file is not one, a chapter past the end of a timeline's video, a disc too small for the project.
/// Which of them were put in.
fn troubled(project: &mut Project, files: &Files, seed: u64) -> Vec<&'static str> {
    let mut dice = Dice(seed.wrapping_mul(0xA24B_AED4_963E_E407) | 1);
    let mut troubles = Vec::new();
    let timelines: Vec<_> = project.timelines.keys().copied().collect();
    let some_timeline = |dice: &mut Dice| timelines[dice.below(timelines.len())];
    if dice.one_in(10) {
        let gone = files.dir.join(format!("gone-{seed}.wav"));
        made::tone(&gone).unwrap();
        let asset = project.add_asset(&gone);
        std::fs::remove_file(&gone).unwrap();
        if let Ok(asset) = asset {
            let mut track = AudioTrack::of(asset);
            track.language = "en".to_owned();
            let timeline = some_timeline(&mut dice);
            project.timeline_mut(timeline).unwrap().audio.push(track);
            troubles.push("a sound gone");
        }
    }
    if dice.one_in(10)
        && let Ok(asset) = project.add_asset(&files.broken)
    {
        let timeline = some_timeline(&mut dice);
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(asset));
        troubles.push("a sound that is not one");
    }
    if dice.one_in(10) {
        // 9 s into the 6 s of video.
        let timeline = some_timeline(&mut dice);
        let _ = project.add_chapter(timeline, Tick(254_016_000_000 * 9), None);
        troubles.push("a chapter past the end");
    }
    if dice.one_in(10) {
        project.settings.capacity = Capacity::Custom {
            bytes: 4_000_000 + 1_000_000 * u64::try_from(dice.below(12)).unwrap(),
        };
        troubles.push("a disc too small");
    }
    troubles
}

/// The asset of the file `path` in `project`, added if it is not there.
fn asset_of(project: &mut Project, path: &Path) -> AssetId {
    let absolute = std::path::absolute(path).unwrap();
    let found = (project.assets.values())
        .find(|asset| Path::new(&asset.path) == absolute)
        .map(|asset| asset.id);
    found.unwrap_or_else(|| project.add_asset(path).unwrap())
}

/// M6.1720: now and then (by dice of their own, as [`troubled`]'s): what the projects above do not have. A video's own rate
/// kept constant (a CBR preset's: a clip shorter than 15 s at a constant rate); two to five PCM sounds on a title; a title of
/// PAL video, and on an SD Blu-ray one of HD video (other formats than the disc's, converted); a video on a 4:3 title and a
/// 16:9 one; a dual-layer disc; a title of the video joined to itself, its clips now and then trimmed (as it is on an NTSC
/// DVD or SD Blu-ray: 12 to 24 s of it); and on an HD Blu-ray, made 720p59.94, titles of HD video it keeps as it is (MPEG-2
/// and H.264), joined and trimmed. M6.1728: and on one of H.264, titles of 1080i and SD beside its own on a disc they fill;
/// M6.1735: or on one so small that its target is below 3.84 Mbit/s; M6.1745: or titles of SD on one they fill, of a target
/// at a step of their rates. Which of them were put in.
fn shaped(project: &mut Project, files: &Files, seed: u64) -> Vec<&'static str> {
    let mut dice = Dice(seed.wrapping_mul(0x8CB9_2BA7_2F3D_8DD7) | 1);
    let mut shapes = Vec::new();
    let kind = project.settings.kind;
    let sd = kind == DiscKind::Dvd || project.settings.bd_video.is_sd();
    // The timelines with video (not the empty ones).
    let with_video = |project: &Project| -> Vec<TimelineId> {
        (project.timelines.iter())
            .filter(|(_, timeline)| project.assets.contains_key(&timeline.video))
            .map(|(id, _)| *id)
            .collect()
    };
    let some_timeline = |project: &Project, dice: &mut Dice| {
        let timelines = with_video(project);
        (!timelines.is_empty()).then(|| timelines[dice.below(timelines.len())])
    };
    // The first clips of `timeline` (up to three) trimmed: at their start by up to 28 frames of the disc's standard, at their
    // end (two in three) to 61 to 90 of a 3 s clip, 121 to 180 of a 6 s one.
    let trimmed = |project: &mut Project, timeline: TimelineId, frames: u32, dice: &mut Dice| {
        let found = project.timeline_mut(timeline).unwrap();
        let clips = 1 + found.more_video.len();
        found.video_trims = (0..clips.min(3))
            .map(|_| {
                let start = [0, 1, 7, 15, 28][dice.below(5)];
                let end = (!dice.one_in(3)).then(|| {
                    frames
                        - u32::try_from(dice.below(usize::try_from(frames / 3).unwrap())).unwrap()
                });
                ClipTrim { start, end }
            })
            .collect();
    };
    if kind == DiscKind::BluRay && !sd && dice.one_in(2) {
        project.settings.bd_video = BdVideo::Hd720p59;
        project.settings.standard = VideoStandard::Ntsc;
        let (mpeg2, h264) = files.hd();
        for path in [mpeg2, h264] {
            let video = asset_of(project, path);
            let timeline = project.add_timeline(video, None).unwrap();
            let joined = dice.below(3);
            project.timeline_mut(timeline).unwrap().more_video = vec![video; joined];
            if dice.one_in(2) {
                trimmed(project, timeline, 90, &mut dice);
            }
        }
        shapes.push("titles of HD video kept, joined and trimmed");
        // (Its MPEG-2 converted at a constant rate of its own instead, as MPEG-2 or H.264.)
        if dice.one_in(3) {
            let video = asset_of(project, mpeg2);
            let found = project.assets.get_mut(&video).unwrap();
            let kbps = [15_000, 25_000][dice.below(2)];
            found.bluray_transcode = Some(BlurayTranscode {
                kbps,
                max_kbps: kbps,
                preset: String::new(),
                quality: BEST_QUALITY,
                mode: TranscodeMode::Cbr,
            });
            found.bluray_codec = Some([BdCodec::Mpeg2, BdCodec::H264][dice.below(2)]);
            shapes.push("titles of HD video converted at a constant rate");
        }
    }
    if dice.one_in(4) {
        let video = asset_of(project, &files.video);
        let kbps = match (kind, sd) {
            (DiscKind::Dvd, _) => [2_500, 4_000, 6_000, 8_000][dice.below(4)],
            (DiscKind::BluRay, true) => [4_000, 8_000, 15_000][dice.below(3)],
            (DiscKind::BluRay, false) => [8_000, 15_000, 25_000][dice.below(3)],
        };
        let found = project.assets.get_mut(&video).unwrap();
        match kind {
            DiscKind::Dvd => {
                found.transcode_kbps = Some(kbps);
                found.transcode_mode = TranscodeMode::Cbr;
            }
            DiscKind::BluRay => {
                found.bluray_transcode = Some(BlurayTranscode {
                    kbps,
                    max_kbps: kbps,
                    preset: String::new(),
                    quality: BEST_QUALITY,
                    mode: TranscodeMode::Cbr,
                });
            }
        }
        shapes.push("a rate of its own kept constant");
    }
    if dice.one_in(4)
        && let Some(timeline) = some_timeline(project, &mut dice)
    {
        let tone = asset_of(project, &files.tone);
        let found = project.timeline_mut(timeline).unwrap();
        for language in ["fr", "de", "es"].into_iter().take(1 + dice.below(3)) {
            let mut track = AudioTrack::of(tone);
            track.language = language.to_owned();
            found.audio.push(track);
        }
        if found.audio.len() < 2 {
            found.audio.push(AudioTrack::of(tone));
        }
        shapes.push("two to five PCM sounds");
    }
    if dice.one_in(if kind == DiscKind::BluRay && sd { 2 } else { 4 }) {
        let pal = asset_of(project, &files.pal);
        let _ = project.add_timeline(pal, None).unwrap();
        shapes.push("a title of PAL video");
    }
    if kind == DiscKind::BluRay && sd && dice.one_in(3) {
        let hd = asset_of(project, files.hd().0);
        let _ = project.add_timeline(hd, None).unwrap();
        shapes.push("a title of HD video on an SD disc");
    }
    if sd
        && dice.one_in(4)
        && let Some(timeline) = some_timeline(project, &mut dice)
    {
        let found = project.timeline_mut(timeline).unwrap();
        found.widescreen = Some(false);
        let video = found.video;
        let wide = project.add_timeline(video, None).unwrap();
        project.timeline_mut(wide).unwrap().widescreen = Some(true);
        shapes.push("a video on a 4:3 title and a 16:9 one");
    }
    if dice.one_in(4) {
        let video = asset_of(project, &files.video);
        let timeline = project.add_timeline(video, None).unwrap();
        project.timeline_mut(timeline).unwrap().more_video = vec![video; 1 + dice.below(3)];
        if dice.one_in(2) {
            trimmed(project, timeline, 180, &mut dice);
        }
        shapes.push("a title of the video joined to itself");
    }
    let held = held_shape(project, files, seed);
    if held.is_none() {
        let lowest = lowest_shape(project, files, seed);
        if lowest.is_none() {
            shapes.extend(stepped_shape(project, files, seed));
        }
        shapes.extend(lowest);
    }
    shapes.extend(held);
    if dice.one_in(5) && !matches!(project.settings.capacity, Capacity::Custom { .. }) {
        project.settings.capacity = match kind {
            DiscKind::Dvd => Capacity::Dvd9,
            DiscKind::BluRay => Capacity::Bd50,
        };
        shapes.push("a dual-layer disc");
    }
    shapes
}

/// M6.1728 (by dice of its own, now and then): on an HD Blu-ray of H.264 (720p59.94 or 1080p), beside its SD titles, a title of
/// 1080i (of the HD video, now and then with a chapter in it) and on 1080p one of the HD video converted at the disc's
/// target, on a disc of 80 to 95 % of what its titles take at the highest rates: its target between its caps, and the
/// titles of 1080i and SD held at their highest rates (MPEG-2's: 32 and 9 Mbit/s) or not as it goes. What was put in.
fn held_shape(project: &mut Project, files: &Files, seed: u64) -> Option<&'static str> {
    let mut held = Dice(seed.wrapping_mul(0xA24B_AED4_963E_E407) | 1);
    let video = project.settings.bd_video;
    if project.settings.kind != DiscKind::BluRay
        || !matches!(video, BdVideo::Hd720p59 | BdVideo::Hd1080p23)
        || matches!(project.settings.capacity, Capacity::Custom { .. })
        || !held.one_in(2)
    {
        return None;
    }
    let timeline = interlaced_title(project, files);
    if held.one_in(2) {
        let at = Tick(254_016_000_000 * 3 / 2);
        project.add_chapter(timeline, at, None).unwrap();
    }
    if video == BdVideo::Hd1080p23 {
        let hd = asset_of(project, files.hd().1);
        project.assets.get_mut(&hd).unwrap().bluray_video = Some(BdVideo::Hd1080p23);
        let _ = project.add_timeline(hd, None).unwrap();
    }
    if let Ok(estimate) = disccraft_dvd::estimate(project) {
        let share = [80, 88, 95][held.below(3)];
        project.settings.capacity = Capacity::Custom {
            bytes: estimate.estimated_bytes / 100 * share,
        };
    }
    Some("titles of 1080i and SD beside the disc's own on a disc they fill")
}

/// A title of the HD video (of a copy of its MPEG-2) made 1080i59.94.
fn interlaced_title(project: &mut Project, files: &Files) -> TimelineId {
    let copy = files.dir.join("hd-interlaced.m2v");
    if !copy.is_file() {
        std::fs::copy(files.hd().0, &copy).unwrap();
    }
    let interlaced = asset_of(project, &copy);
    project.assets.get_mut(&interlaced).unwrap().bluray_video = Some(BdVideo::Hd1080i59);
    project.add_timeline(interlaced, None).unwrap()
}

/// M6.1735 (by dice of its own, now and then, where [`held_shape`] put nothing in): on an HD Blu-ray of H.264 (720p59.94
/// or 1080p), beside its SD titles, a title of 1080i (of the HD video) on a disc so small that its target is below 3.84
/// Mbit/s, where the build encodes 1080i's MPEG-2 at its lowest rate (8 Mbit/s) and below 3.75 SD's (2.5 Mbit/s): the
/// smallest disc its titles fit on (of the lowest target, 3 Mbit/s, which the estimate may find too small), the largest of
/// that target, the smallest of 3.5 Mbit/s, or halfway from it to the smallest of 3.84. What was put in.
fn lowest_shape(project: &mut Project, files: &Files, seed: u64) -> Option<&'static str> {
    let mut low = Dice(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93) | 1);
    if project.settings.kind != DiscKind::BluRay
        || !matches!(
            project.settings.bd_video,
            BdVideo::Hd720p59 | BdVideo::Hd1080p23
        )
        || matches!(project.settings.capacity, Capacity::Custom { .. })
        || !low.one_in(2)
    {
        return None;
    }
    let _ = interlaced_title(project, files);
    let capacity = project.settings.capacity;
    let found = [1, 3_500, 3_840].map(|least| smallest_disc(project, capacity, least));
    let [Some(first), Some(higher), Some(last)] = found else {
        project.settings.capacity = capacity;
        return Some(
            "a title of 1080i beside the disc's own (on a disc its rates are not worked out of)",
        );
    };
    let bytes = [
        first,
        higher - (1 << 10),
        higher,
        higher + (last - higher) / 2,
    ][low.below(4)];
    project.settings.capacity = Capacity::Custom { bytes };
    Some("a title of 1080i beside the disc's own on a disc of a target below 3.84 Mbit/s")
}

/// The smallest disc (to 1 KiB) of `project` of a target of `least` kbit/s or more, if `capacity` is.
fn smallest_disc(project: &mut Project, capacity: Capacity, least: u32) -> Option<u64> {
    let target = |project: &mut Project, bytes| {
        project.settings.capacity = Capacity::Custom { bytes };
        let budget = disccraft_dvd::hd_budget(project).ok().flatten();
        budget.is_some_and(|budget| budget.target_kbps >= least)
    };
    let (mut below, mut at) = (0, capacity.bytes());
    if !target(project, at) {
        return None;
    }
    while at - below > 1 << 10 {
        let half = below + (at - below) / 2;
        if target(project, half) {
            at = half;
        } else {
            below = half;
        }
    }
    Some(at)
}

/// M6.1745 (by dice of its own, now and then, where [`held_shape`] and [`lowest_shape`] put nothing in): on an HD Blu-ray of
/// H.264 (720p59.94 or 1080p), one to four titles of SD more (of the SD video, now and then with a chapter in it, and now
/// and then a title of 1080i too), on the smallest disc of a target of 4.5 to 13.5 Mbit/s or the largest below it: where
/// the build encodes their MPEG-2 at rates rounded down to a step below their shares of the target, as the estimate now
/// counts them, and their titles fill the disc. What was put in.
fn stepped_shape(project: &mut Project, files: &Files, seed: u64) -> Option<&'static str> {
    let mut stepped = Dice(seed.wrapping_mul(0x9FB2_1C65_1E98_DF25) | 1);
    if project.settings.kind != DiscKind::BluRay
        || !matches!(
            project.settings.bd_video,
            BdVideo::Hd720p59 | BdVideo::Hd1080p23
        )
        || matches!(project.settings.capacity, Capacity::Custom { .. })
        || !stepped.one_in(2)
    {
        return None;
    }
    let sd = asset_of(project, &files.video);
    for _ in 0..=stepped.below(4) {
        let timeline = project.add_timeline(sd, None).unwrap();
        if stepped.one_in(2) {
            let at = Tick(254_016_000_000 * 3);
            project.add_chapter(timeline, at, None).unwrap();
        }
    }
    if stepped.one_in(3) {
        let _ = interlaced_title(project, files);
    }
    let capacity = project.settings.capacity;
    let least = [4_500, 5_000, 6_000, 7_500, 9_000, 11_000, 13_500][stepped.below(7)];
    let Some(smallest) = smallest_disc(project, capacity, least) else {
        project.settings.capacity = capacity;
        return Some(
            "titles of SD beside the disc's own (on a disc its rates are not worked out of)",
        );
    };
    let below = stepped.one_in(2);
    let bytes = if below {
        smallest.saturating_sub(1 << 10)
    } else {
        smallest
    };
    project.settings.capacity = Capacity::Custom { bytes };
    Some("titles of SD beside the disc's own on a disc they fill, of a target at a step of theirs")
}

/// What the check says of `project` and what the estimate makes of it, each caught if it panics. (The estimate the
/// window, the CLI and the check tell, without what the build leaves off: [`disccraft_check::usage`].)
fn looked_at(project: &Project) -> Result<(Vec<Problem>, String), String> {
    let problems = catch_unwind(AssertUnwindSafe(|| disccraft_check::check_project(project)))
        .map_err(|_| "the check panicked".to_owned())?;
    let estimate = catch_unwind(AssertUnwindSafe(|| disccraft_check::usage(project)))
        .map_err(|_| "the estimate panicked".to_owned())?;
    Ok((problems, format!("{estimate:?}")))
}

/// The size of the image a build of `project` made at `iso` (its cache `cache`), or why it stopped.
fn built(project: &Project, iso: &Path, cache: &Path) -> Result<Result<u64, String>, String> {
    let options = BuildOptions {
        output: OutputKind::Iso,
        path: iso.to_path_buf(),
        cache: Some(cache.to_path_buf()),
        audio_language: None,
        project_cache: None,
    };
    let report = catch_unwind(AssertUnwindSafe(|| {
        build_with_progress(project, &options, &mut |_, _| {})
    }))
    .map_err(|_| "the build panicked".to_owned())?;
    Ok(report.map(|_| std::fs::metadata(iso).map_or(0, |found| found.len())))
}

/// What one seed's project went through; what was not as it should be, if anything.
struct Tried {
    disc: String,
    /// The estimate and the size of the image (`None`: the build stopped).
    sizes: Option<(u64, u64)>,
    /// The errors the check found, as it tells them.
    errors: Vec<String>,
    /// What [`troubled`] and [`shaped`] put in the project.
    troubles: Vec<&'static str>,
}

/// The codes of `problems` that are errors.
fn error_codes(problems: &[Problem]) -> Vec<&str> {
    (problems.iter())
        .filter(|problem| problem.severity == Severity::Error)
        .map(|problem| problem.code.as_str())
        .collect()
}

/// The errors among `problems`, as the check tells them.
fn errors_of(problems: &[Problem]) -> Vec<String> {
    (problems.iter())
        .filter(|problem| problem.severity == Severity::Error)
        .map(|problem| format!("{}: {}", problem.code, problem.message))
        .collect()
}

fn try_seed(dir: &Path, files: &Files, seed: u64) -> Result<Tried, String> {
    let (project, troubles) = project_of(files, seed);
    let disc = format!(
        "{:?} {:?} {:?}",
        project.settings.kind, project.settings.standard, project.settings.bd_video
    );
    let first = looked_at(&project)?;
    if looked_at(&project)? != first {
        return Err("the check or the estimate said otherwise the second time".to_owned());
    }
    let saved = dir.join(format!("checked-{seed}.disccraft"));
    disccraft_project::save(&project, &saved).map_err(|error| format!("not saved: {error}"))?;
    let opened = disccraft_project::load(&saved).map_err(|error| format!("not opened: {error}"))?;
    let _ = std::fs::remove_file(&saved);
    let again = looked_at(&opened)?;
    // (In another order: a file gone since it was added is offline in the project opened again, which the project's own
    // check tells of before the rest.)
    let in_order = |(problems, estimate): &(Vec<Problem>, String)| {
        let mut problems: Vec<String> = problems
            .iter()
            .map(|problem| format!("{problem:?}"))
            .collect();
        problems.sort();
        (problems, estimate.clone())
    };
    if in_order(&again) != in_order(&first) {
        return Err(format!(
            "saved and opened again, the check or the estimate said otherwise: {:?} then {:?}",
            first, again
        ));
    }
    let (problems, estimate) = first;
    let iso = dir.join(format!("checked-{seed}.iso"));
    let made = built(&project, &iso, &dir.join("cache"))?;
    let _ = std::fs::remove_file(&iso);
    let _ = std::fs::remove_dir_all(dir.join(format!("checked-{seed}.files")));
    // What the check finds no error in builds (a build that stops was told of by an error).
    let bytes = match made {
        Ok(bytes) => bytes,
        Err(_) if disccraft_project::has_errors(&problems) => {
            return Ok(Tried {
                disc,
                sizes: None,
                errors: errors_of(&problems),
                troubles,
            });
        }
        Err(error) => {
            return Err(format!(
                "the build stopped, and the check found no error ({problems:?}): {error}"
            ));
        }
    };
    let Ok(estimated) = disccraft_check::usage(&project) else {
        return Err(format!(
            "the build made {bytes} bytes, the estimate failed (the check's errors: {:?}): {estimate}",
            error_codes(&problems)
        ));
    };
    // What the video converted at the estimate's rate takes of it, at most. (M6.1720: and the menus, each still one counted
    // as a photo with its buttons takes: those of these projects have none; and of each clip converted at a rate of its own
    // kept constant, the decoder's buffer.)
    let converted = (estimated.transcode_seconds * f64::from(estimated.video_bitrate) / 8.0) as u64;
    let menus = estimated.menu_bytes;
    let buffers = constant_buffers(&project);
    let chapters = chapters_counted(&project);
    let estimated = estimated.estimated_bytes;
    if std::env::var_os("DISCCRAFT_CHECKED_SIZES").is_some() {
        println!(
            "sizes {disc}: image {bytes}, estimate {estimated}, image - estimate {}, converted {converted}, menus \
             {menus}, buffers {buffers}, chapters {chapters}: {estimate}",
            i128::from(bytes) - i128::from(estimated)
        );
    }
    if bytes.saturating_sub(estimated) > OVER
        || bytes + converted + menus + buffers + chapters + under(&project) < estimated
    {
        return Err(format!(
            "the image is {bytes} bytes, the estimate {estimated} (of video converted, {converted}; of menus, {menus}; \
             of buffers, {buffers}; of chapters, {chapters}; the check's errors: {:?}): {estimate}",
            error_codes(&problems)
        ));
    }
    Ok(Tried {
        disc,
        sizes: Some((estimated, bytes)),
        errors: errors_of(&problems),
        troubles,
    })
}

/// M6.1737: what the estimate of a Blu-ray in HD `project` counts of the groups of pictures the build encodes again around
/// the chapters of the titles it converts ([`disccraft_dvd::HdBudget::chapter_bytes`]), bytes, which these short videos of
/// noise may not take (their encoders' keys on the chapters already, or groups of a few pictures): the estimate of seed 47
/// (1080i59.94, an SD video's MPEG-2 joined to itself four times at a constant rate of its own, with chapters) is 1.15 MB more
/// for them (M6.1755: 192 kB, as a constant rate's are counted).
fn chapters_counted(project: &Project) -> u64 {
    let Ok(Some(budget)) = disccraft_dvd::hd_budget(project) else {
        return 0;
    };
    project
        .timelines
        .keys()
        .map(|id| budget.chapter_bytes(*id))
        .sum()
}

/// M6.1720: the buffers of the clips of `project`'s timelines whose video is converted at a rate of its own kept constant (a
/// CBR preset's, [`shaped`]): of MPEG-2's, [`SD_BUFFER`] and [`HD_BUFFER`] (H.264 is counted at its rate).
fn constant_buffers(project: &Project) -> u64 {
    let constant = |video: &AssetId| {
        project
            .assets
            .get(video)
            .is_some_and(|asset| match project.settings.kind {
                DiscKind::Dvd => {
                    asset.transcode_kbps.is_some() && asset.transcode_mode == TranscodeMode::Cbr
                }
                DiscKind::BluRay => (asset.bluray_transcode.as_ref())
                    .is_some_and(|setting| setting.mode == TranscodeMode::Cbr),
            })
    };
    let buffer = |timeline: &disccraft_project::Timeline| match project.settings.kind {
        DiscKind::Dvd => SD_BUFFER,
        DiscKind::BluRay if !disccraft_dvd::asset_bd_mpeg2(project, timeline.video) => 0,
        DiscKind::BluRay if disccraft_dvd::title_bd_video(project, timeline).is_sd() => SD_BUFFER,
        DiscKind::BluRay => HD_BUFFER,
    };
    let clips = project.timelines.values().map(|timeline| {
        let videos = timeline.videos();
        let clips = videos.iter().filter(|video| constant(video)).count();
        u64::try_from(clips).unwrap() * buffer(timeline)
    });
    clips.sum()
}

/// The seeds the gate tries (without `DISCCRAFT_CHECKED_FIRST` and `DISCCRAFT_CHECKED_SEEDS`). M6.1720: each kind of
/// disc and between them each of [`shaped`]'s and [`troubled`]'s, in 31 to 33 s in the gate's build (alone; 6 makes the
/// HD video): 6 an NTSC SD Blu-ray with titles of PAL and of HD video and a chapter past the end; 47 an HD one
/// (1080i59.94) of an SD video converted at a constant rate of its own and joined to itself, and a chapter past the
/// end; 201 a PAL DVD of NTSC video at a constant rate of its own; 542 an NTSC SD Blu-ray too small for its menus and
/// subtitles (the build stops); 744 an NTSC DVD at a constant rate of its own with PCM sounds, PAL video and two
/// layers; 799 an HD one (1080i59.94) with a file that is not a sound (the build stops) and PCM sounds; 851 an HD one
/// (720p59.94) with HD video kept, joined, trimmed and converted at a constant rate; 857 a PAL DVD whose build stops (a
/// sound gone, too small, a chapter past the end, 4:3 and 16:9); 864 an NTSC DVD too small for it, built all the same;
/// 986 a PAL SD Blu-ray of NTSC video at a constant rate of its own, HD video, 4:3 and 16:9, a title joined to itself
/// and two layers. M6.1735: and 439 an HD one (1080p) with a title of 1080i on a disc of a target below 3.84 Mbit/s (3.5
/// Mbit/s: 10 s more in a release build).
const GATE_SEEDS: [u64; 11] = [6, 47, 201, 439, 542, 744, 799, 851, 857, 864, 986];

/// A number from the environment, or `default`.
fn number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

#[test]
fn random_projects_are_checked_estimated_and_built_alike() {
    let dir = TempDir::new("checked-at-random").unwrap();
    let files = Files::write(dir.path());
    let ranged = ["DISCCRAFT_CHECKED_FIRST", "DISCCRAFT_CHECKED_SEEDS"]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    let first = number("DISCCRAFT_CHECKED_FIRST", 1);
    let count = number("DISCCRAFT_CHECKED_SEEDS", 4);
    let seeds: Vec<u64> = if ranged {
        (first..first + count).collect()
    } else {
        GATE_SEEDS.to_vec()
    };
    let count = seeds.len();
    let mut wrong = Vec::new();
    // The builds that stopped, and those built of projects the check found an error in. (Those are let be: a disc the
    // estimate makes larger than its capacity is built all the same, with a warning, M6.1616; and of seeds 105 and 233
    // the check calls a disc too large that the build fits, the estimate's to mend, M6.1712.)
    let (mut stopped, mut told) = (0, 0);
    for seed in seeds.iter().copied() {
        let started = std::time::Instant::now();
        match try_seed(dir.path(), &files, seed) {
            Ok(tried) => {
                stopped += usize::from(tried.sizes.is_none());
                told += usize::from(tried.sizes.is_some() && !tried.errors.is_empty());
                if std::env::var_os("DISCCRAFT_CHECKED_SIZES").is_some() {
                    println!(
                        "seed {seed} {}: {:?}, errors {:?}, put in {:?} ({:.1} s)",
                        tried.disc,
                        tried.sizes,
                        tried.errors,
                        tried.troubles,
                        started.elapsed().as_secs_f64()
                    );
                }
            }
            Err(error) => {
                let (project, troubles) = project_of(&files, seed);
                wrong.push(format!(
                    "seed {seed}: {error}\n  put in {troubles:?}\n{}",
                    described(&project)
                ));
            }
        }
    }
    println!(
        "{count} projects ({}): {stopped} builds stopped, {told} built of projects the check found errors in",
        if ranged {
            format!("seeds {first} on")
        } else {
            format!("seeds {GATE_SEEDS:?}")
        }
    );
    assert!(
        wrong.is_empty(),
        "{} of {count} projects:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
