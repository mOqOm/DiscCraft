//! M6.1650: the black a Blu-ray's title made in HD (or in SD as H.264) plays, as the disc's estimate counts it: in a gap
//! between its clips, after its video while its sound, its subtitles, a chapter or its kept black go on, and over a timeline
//! of sound alone. The build encodes it in the title's coding, a part of it at each chapter in it (`disccraft_bd`'s
//! `black_part`). Its size is the same at every bit rate (measured at 3, 12 and 25 Mbit/s of H.264 and 8, 25 and 32 of
//! MPEG-2: the same bytes but for a few of the stream's headers), and the processor always encodes it (the hardware
//! encoders do not), so each coding's is encoded once, two groups of pictures of it, and counted by them. It was counted
//! for nothing after the video and under sound alone (a minute of sound alone on a 720p disc, 2.79 MB of a title of 3.07;
//! as MPEG-2, 2.79 of 5.65), and a gap as video at the title's rate (50 seconds between two clips, 185 MB of a title of 48).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use disccraft_project::{BdVideo, Project, Timeline};
use disccraft_transcode::hd::{HdCodec, HdOptions};

/// What a picture's PES packet takes in front of it, bytes: its header with both its times.
const PES_HEADER: u64 = 19;
/// What a transport packet carries of a PES packet, and what its source packet takes of a Blu-ray.
const PACKET_PAYLOAD: u64 = 184;
const SOURCE_PACKET: u64 = 192;

/// The black of one coding as its encoder makes it: the bytes of each picture of its first group of pictures and of the
/// next one, as every one after it is (a byte or so apart).
#[derive(Debug)]
struct Black {
    first: Vec<u32>,
    then: Vec<u32>,
}

/// The black of the titles of a timeline: its pictures, and the bytes of its stream and of the transport stream's packets
/// that carry them (each picture in a PES packet of its own).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct HdBlack {
    pub(crate) pictures: u64,
    pub(crate) stream: u64,
    pub(crate) packets: u64,
    /// The parts it is made in (a file each, with its index).
    pub(crate) parts: u64,
}

impl HdBlack {
    fn add(&mut self, other: HdBlack) {
        self.pictures = self.pictures.saturating_add(other.pictures);
        self.stream = self.stream.saturating_add(other.stream);
        self.packets = self.packets.saturating_add(other.packets);
        self.parts = self.parts.saturating_add(other.parts);
    }

    /// The bytes its files take in the cache: each part's stream, and its index (a header of 8 bytes and 29 for each
    /// picture: `disccraft_transcode::hd::write_h264_index`).
    fn in_cache(self) -> u64 {
        self.stream
            .saturating_add(self.parts.saturating_mul(8))
            .saturating_add(self.pictures.saturating_mul(29))
    }
}

/// The black that `timeline` of `project` plays in `spans` (seconds from the start of its title), as its build makes it:
/// in the title's coding (that of the last of its clips that goes on the disc as it is, MPEG-2 when `kept_mpeg2` says so),
/// a part from each chapter in it on. Nothing for a title whose coding cannot be encoded here.
pub(crate) fn black_of(
    project: &Project,
    timeline: &Timeline,
    spans: &[(f64, f64)],
    kept_mpeg2: Option<bool>,
) -> HdBlack {
    let mut black = HdBlack::default();
    if spans.is_empty() {
        return black;
    }
    let Some(options) = black_options(project, timeline, kept_mpeg2) else {
        return black;
    };
    let Some(made) = made(&options) else {
        return black;
    };
    let rate = f64::from(options.fps_num) / f64::from(options.fps_den.max(1));
    // `as` saturates, and takes what is no number as 0; a title's pictures are far inside the range.
    let picture = |seconds: f64| (seconds * rate).round().max(0.0) as u64;
    let chapters: Vec<u64> = timeline
        .chapters
        .iter()
        .map(|chapter| picture(chapter.time.0 as f64 / TICKS_PER_SECOND))
        .collect();
    for &(start, end) in spans {
        let (from, to) = (picture(start), picture(end));
        let pictures = to.saturating_sub(from);
        if pictures == 0 {
            continue;
        }
        // (As the build cuts it: a chapter a picture or more inside it.)
        let mut inside: Vec<u64> = chapters
            .iter()
            .filter(|chapter| (from..to).contains(chapter))
            .map(|chapter| chapter - from)
            .collect();
        inside.sort_unstable();
        inside.dedup();
        let mut at = 0_u64;
        for chapter in inside {
            if chapter >= at.saturating_add(1) && chapter.saturating_add(1) <= pictures {
                black.add(run(&made, chapter - at));
                at = chapter;
            }
        }
        black.add(run(&made, pictures - at));
    }
    black
}

/// Ticks a second.
const TICKS_PER_SECOND: f64 = 254_016_000_000.0;

/// The black of `pictures` pictures of `made`'s coding.
fn run(made: &Black, pictures: u64) -> HdBlack {
    let packets = |bytes: u32| {
        (u64::from(bytes) + PES_HEADER)
            .div_ceil(PACKET_PAYLOAD)
            .saturating_mul(SOURCE_PACKET)
    };
    let sum = |sizes: &[u32]| {
        sizes
            .iter()
            .fold((0_u64, 0_u64), |(stream, carried), bytes| {
                (
                    stream.saturating_add(u64::from(*bytes)),
                    carried.saturating_add(packets(*bytes)),
                )
            })
    };
    let first = usize::try_from(pictures).map_or(made.first.len(), |n| n.min(made.first.len()));
    let (mut stream, mut carried) = sum(made.first.get(..first).unwrap_or_default());
    let rest = pictures.saturating_sub(first as u64);
    let group = made.then.len() as u64;
    if rest > 0 && group > 0 {
        let (whole_stream, whole_carried) = sum(&made.then);
        let groups = rest / group;
        let left = usize::try_from(rest % group).unwrap_or(0);
        let (part_stream, part_carried) = sum(made.then.get(..left).unwrap_or_default());
        stream = stream
            .saturating_add(groups.saturating_mul(whole_stream))
            .saturating_add(part_stream);
        carried = carried
            .saturating_add(groups.saturating_mul(whole_carried))
            .saturating_add(part_carried);
    }
    HdBlack {
        pictures,
        stream,
        packets: carried,
        parts: 1,
    }
}

/// The encoder's settings of the black of `timeline`'s title as `disccraft_bd` makes it (its `title_options` at the title's
/// width, in the title's coding: `in_coding`), at its codec's usual rates (the black's size does not change with them): an
/// HD format's, an SD Blu-ray's H.264 (M10.41), an SD format of its own (M6.1414). `None` for an SD title made as a DVD's
/// MPEG-2.
fn black_options(
    project: &Project,
    timeline: &Timeline,
    kept_mpeg2: Option<bool>,
) -> Option<HdOptions> {
    let video = crate::title_bd_video(project, timeline);
    let mpeg2 = crate::title_bd_codec(project, timeline).mpeg2(video);
    let sd = video.is_sd();
    if video == BdVideo::Sd && !project.settings.bd_sd_h264() {
        return None;
    }
    let ((coded, height), (fps_num, fps_den)) = video.coded(project.settings.standard);
    // (The 1440 x 1080 formats are coded 1440 wide; a title of mostly HDV's clips that go on as they are, at 1440 too:
    // M6.388, M6.1388.)
    let frame = video.hd().map_or(coded, |(width, ..)| width);
    let format = crate::BdVideoFormat {
        width: coded,
        height,
        rate: (fps_num, fps_den),
        interlaced: sd || video.interlaced(),
    };
    let narrow = match mpeg2 {
        _ if coded != frame => None,
        true => crate::narrow_mpeg2_width(project, timeline, format),
        false => crate::narrow_h264_width(project, timeline, format),
    };
    let (target_kbps, max_kbps) = match (sd, mpeg2) {
        (false, _) => super::hd_default_kbps(mpeg2),
        (true, true) => (8_000, 9_800),
        (true, false) => (6_000, 12_000),
    };
    let codec = |mpeg2: bool| {
        if mpeg2 { HdCodec::Mpeg2 } else { HdCodec::H264 }
    };
    Some(HdOptions {
        width: narrow.unwrap_or(coded),
        height,
        fps_num,
        fps_den,
        target_kbps,
        max_kbps,
        codec: codec(kept_mpeg2.unwrap_or(mpeg2)),
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        // H.264 of an interlaced format (and SD's) is coded as interlaced frames (as the title's coding has it, whatever
        // the coding of a clip that goes on as it is).
        interlaced: !mpeg2 && (sd || video.interlaced()),
        wide: sd && timeline.wide(&project.settings),
        preset: Default::default(),
    })
}

/// The black of each coding encoded so far (`None`: one that could not be).
static MADE: Mutex<Vec<(HdOptions, Option<Arc<Black>>)>> = Mutex::new(Vec::new());

/// The black of `options`' coding: encoded the first time it is asked for (two groups of pictures and a picture).
fn made(options: &HdOptions) -> Option<Arc<Black>> {
    let mut known = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, black)) = known.iter().find(|(made, _)| made == options) {
        return black.clone();
    }
    let black = encode(options).map(Arc::new);
    known.push((options.clone(), black.clone()));
    black
}

/// [`made`]'s black, encoded.
fn encode(options: &HdOptions) -> Option<Black> {
    let group = u64::from(disccraft_transcode::hd::longest_gop(options)).max(1);
    let sizes =
        disccraft_transcode::hd::black_picture_sizes(group.saturating_mul(2) + 1, options).ok()?;
    let keys: Vec<usize> = sizes
        .iter()
        .enumerate()
        .filter(|(_, (_, key))| *key)
        .map(|(at, _)| at)
        .collect();
    let (second, third) = (*keys.get(1)?, keys.get(2).copied().unwrap_or(sizes.len()));
    let bytes = |range: std::ops::Range<usize>| -> Option<Vec<u32>> {
        Some(sizes.get(range)?.iter().map(|(bytes, _)| *bytes).collect())
    };
    Some(Black {
        first: bytes(0..second)?,
        then: bytes(second..third)?,
    })
}

/// M6.1650: the note in `cache_dir` that names the files of the black of the title of `timeline` of `project` (as the build
/// is given it) that the Blu-ray build encodes, and their rates, by what the title is made of (as a DVD's note of its video:
/// `title_note`); `None` when a file it plays cannot be read.
fn hd_black_note(project: &Project, timeline: &Timeline, cache_dir: &Path) -> Option<PathBuf> {
    let (seed, _) = super::cache_room::title_seed(project, timeline, b"hd black note")?;
    Some(crate::cache::file(
        cache_dir,
        &format!("{seed:016x}.hd-black-note"),
    ))
}

/// M6.1650: the notes of the black of the titles of `project` (as the build is given it) that a Blu-ray's build into
/// `cache_dir` encodes ([`note_hd_blacks`]), worked out before it changes the project for itself.
#[must_use]
pub fn hd_black_notes_of(project: &Project, cache_dir: &Path) -> super::TitleNotes {
    let encoded = project.timelines.values();
    let notes = encoded
        .filter(|timeline| crate::encodes_title(project, timeline))
        .filter_map(|timeline| Some((timeline.id.0, hd_black_note(project, timeline, cache_dir)?)));
    super::TitleNotes(notes.collect())
}

/// M6.1650: writes each of `notes` ([`hd_black_notes_of`]) whose title `black` (by its timeline's id) gives the rates of
/// (target and peak, kilobits a second) and the files of its black in `cache_dir`: the rates, then the files' names, a line
/// each. A note that cannot be written is left out (the room asked for then counts the black again).
pub fn note_hd_blacks(
    notes: &super::TitleNotes,
    black: impl Fn(u64) -> Option<((u32, u32), Vec<PathBuf>)>,
    cache_dir: &Path,
) {
    for (timeline, note) in &notes.0 {
        let Some(((target, peak), files)) = black(*timeline) else {
            continue;
        };
        let names: Option<BTreeSet<&str>> = files
            .iter()
            .map(|file| file.strip_prefix(cache_dir).ok().and_then(Path::to_str))
            .collect();
        let Some(names) = names.filter(|names| {
            !names.is_empty() && names.iter().all(|name| !name.contains(['/', '\\']))
        }) else {
            continue;
        };
        let mut text = format!("{target} {peak}");
        for name in names {
            text.push('\n');
            text.push_str(name);
        }
        // (Written only when it says other files, so that a build that changes nothing leaves the cache as it was.)
        if fs::read_to_string(note).ok().as_deref() != Some(text.as_str()) {
            let _ = fs::write(note, text);
        }
    }
}

/// Whether `note` ([`hd_black_note`]) is of black made at `rates` and every file it names is there beside it.
fn noted_files(note: &Path, (target, peak): (u32, u32)) -> bool {
    let text = fs::read_to_string(note).unwrap_or_default();
    let mut lines = text.lines().map(str::trim);
    if lines.next() != Some(format!("{target} {peak}").as_str()) {
        return false;
    }
    let mut names = lines.filter(|name| !name.is_empty()).peekable();
    names.peek().is_some() && names.all(|name| note.with_file_name(name).is_file())
}

/// M6.1650: what the build of the title of `timeline` of `project` (as the build is given it) that the Blu-ray build encodes
/// at the rates of `budget` writes into `cache_dir` of its black (in the title's coding, a file and its index for each part:
/// [`black_of`]) when the last build of it did not make it there ([`note_hd_blacks`]), bytes. They were not counted: of a
/// timeline of sound alone, the DVD's black the build made for it and never read was (1.37 MB for a minute of sound, of a
/// black of 0.48 MB in 720p and of 4.3 MB in 1080i's MPEG-2), and of a title whose clips were made before, none.
#[must_use]
pub fn hd_black_made_bytes(
    project: &Project,
    timeline: &Timeline,
    cache_dir: &Path,
    budget: &super::HdBudget,
) -> u64 {
    if !crate::encodes_title(project, timeline) {
        return 0;
    }
    let Some((spans, kept_mpeg2)) = super::hd_budget::black_spans(project, timeline) else {
        return 0;
    };
    if spans.is_empty() {
        return 0;
    }
    let video = crate::title_bd_video(project, timeline);
    let rates = budget.rates_for(video, crate::title_bd_codec(project, timeline).mpeg2(video));
    let noted =
        hd_black_note(project, timeline, cache_dir).is_some_and(|note| noted_files(&note, rates));
    if noted {
        return 0;
    }
    black_of(project, timeline, &spans, kept_mpeg2).in_cache()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{black_options, made, run};
    use disccraft_project::{BdCodec, BdVideo, DiscKind, Project};
    use disccraft_test_support::TempDir;

    /// M6.1650: the black counted of a run of pictures is what the build writes of it (its stream and its index), as its
    /// encoder writes groups of pictures again for a long one, a byte or so a group apart (H.264's numbers; a run of one
    /// picture, a few), for H.264 and MPEG-2 in HD and SD H.264, runs of a picture, of a group and a picture, and of a
    /// minute.
    #[test]
    fn the_black_counted_is_the_black_made() {
        let dir = TempDir::new("dvd-hd-black").unwrap();
        let (es, index) = (dir.join("black.es"), dir.join("black.idx"));
        for (video, codec) in [
            (BdVideo::Hd720p59, BdCodec::Auto),
            (BdVideo::Hd1080i59, BdCodec::Auto),
            (BdVideo::Hd1080i59, BdCodec::H264),
            (BdVideo::Sd, BdCodec::H264),
        ] {
            let mut project = Project::default();
            project.settings.kind = DiscKind::BluRay;
            project.settings.bd_video = video;
            project.settings.bd_codec = codec;
            let id = project.add_empty_timeline(None).unwrap();
            let options = black_options(&project, &project.timelines[&id], None).unwrap();
            let black = made(&options).unwrap();
            let group = black.then.len() as u64;
            for pictures in [1, 2, group, group + 1, 2 * group + 3, 1_201, 3_601] {
                let _ = disccraft_transcode::hd::encode_h264_black(pictures, &es, &index, &options)
                    .unwrap();
                let counted = run(&black, pictures);
                let written = std::fs::metadata(&es).unwrap().len();
                let indexed = std::fs::metadata(&index).unwrap().len();
                let groups = pictures.div_ceil(group);
                let what = format!("{video:?} {codec:?} {pictures}: {counted:?} of {written}");
                assert!(
                    counted.stream.abs_diff(written) <= groups * 2 + 16,
                    "{what}"
                );
                assert_eq!(counted.in_cache() - counted.stream, indexed, "{what}");
                assert_eq!(counted.pictures, pictures, "{what}");
                assert!(counted.packets >= counted.stream + pictures * 19, "{what}");
            }
        }
    }
}
