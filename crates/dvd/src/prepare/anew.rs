//! M6.1122: the GOPs longer than a DVD allows of an MPEG-2 video that goes on the disc as it is but for them. Where they
//! are few, they alone are converted ([`few`]), and the rest is put in as it is: the whole video was, for one GOP.
//!
//! The pictures are coded anew one for one from those the file has, in shorter GOPs that are closed, and are shown for the
//! fields those were (the pulldown of film too). A GOP after them that is open shows pictures before its first one that need
//! the one before it: these are coded with them, and it is closed ([`disccraft_mpeg2venc::without_leading`]). What the
//! multiplexer could not send in time there is made smaller, as where clips meet ([`joins`]).

use super::gops::{LongGop, file_gops, long_ones};
use super::joins::{self, Beside, Made, Piece};
use super::{FNV_OFFSET, fnv1a64, played_parts};
use crate::DvdError;
use crate::source::START_DTS;
use disccraft_mpeg2venc::{Gop, Shown, close_start, one_frame_each, show_as, without_leading};
use disccraft_project::{ClipTrim, DiscKind, Project, VideoStandard};
use disccraft_psmux::es::{Picture, PictureType, parse_cut_video_reader};
use disccraft_transcode::{
    Answers, Groups, RateMode, TranscodeError, TranscodeOptions, transcode_pictures,
};
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The most of what the titles play of a video that is converted on its own, a part in so many. With more, long GOPs are how
/// the video is made: its picture would go from one generation to the other all along, and the rate of the rest could not be
/// chosen for the disc. Then it is converted as a whole, as before.
const A_PART_IN: i64 = 4;

/// The GOPs of a video that are converted, where the rest goes on the disc as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Few {
    /// The frames of the video each is shown for, in order.
    pub(crate) gops: Vec<Range<i64>>,
    /// The frames in one of them, or just after it, where the titles cut the video or have a chapter: a GOP starts there.
    pub(crate) marks: Vec<i64>,
    /// How many frames the titles play of those GOPs, and of all of the video.
    played: (i64, i64),
}

/// The sequence end code.
const END: [u8; 4] = [0, 0, 1, 0xB7];

/// How much more than the bytes they are given (a part in a hundred) the pictures of a run are coded in first, in turn,
/// where they are still sent in time (M6.1233): coded once more they lose some of their detail, and the more so with a
/// GOP after them whose first pictures they take. (With 60 % more the file's long GOP of a 5 Mbps video lost 1.9 of
/// VMAF there, not 4.9.)
const MORE: [u64; 3] = [160, 130, 110];

/// How much more than they took the GOPs that are converted may take on the disc, a part of that: a quarter more and their
/// new I pictures, about a fifth more, make it half; with the most of [`MORE`], 1.6 times that (M6.1233).
pub(super) const TAKE_MORE: f64 = 1.4;

/// How much of the video before a run and after it, in seconds, the multiplexer is seen to send to tell whether the run
/// can take more: its buffer holds less than half a second.
const AROUND: i64 = 10;

/// The GOPs longer than a DVD allows that the titles of `project` play of the video at `path`, when they are few enough to be
/// converted alone, and the titles neither cut the video nor have a chapter where no GOP starts: video that is converted as
/// a whole has one everywhere.
pub(crate) fn few(project: &Project, path: &Path) -> Option<Few> {
    crate::project_look::remembered(project, "few", path, || few_now(project, path))
}

/// [`few`], found now.
fn few_now(project: &Project, path: &Path) -> Option<Few> {
    let standard = project.settings.standard;
    if project.settings.kind != DiscKind::Dvd {
        return None;
    }
    let long = long_ones(path, standard);
    if long.is_empty() {
        return None;
    }
    let gops = file_gops(path, standard)?;
    let mut parts = played_parts(project, path);
    if parts.is_empty() {
        parts.push(ClipTrim::default());
    }
    let parts: Vec<Range<i64>> = parts
        .iter()
        .map(|part| {
            let end = part.end.map_or(gops.frames, i64::from);
            i64::from(part.start)..end.min(gops.frames)
        })
        .collect();
    let long: Vec<Range<i64>> = long
        .iter()
        .map(|gop| {
            let after = gops.starts.partition_point(|start| *start <= gop.start);
            gop.start..gops.starts.get(after).copied().unwrap_or(gops.frames)
        })
        .filter(|gop| {
            parts
                .iter()
                .any(|part| part.start < gop.end && gop.start < part.end)
        })
        .collect();
    let length = |start: i64, end: i64| end.saturating_sub(start).max(0);
    let all: i64 = parts.iter().map(|part| length(part.start, part.end)).sum();
    let anew = parts.iter().flat_map(|part| {
        long.iter()
            .map(|gop| length(gop.start.max(part.start), gop.end.min(part.end)))
    });
    let anew: i64 = anew.sum();
    if long.is_empty() || anew.saturating_mul(A_PART_IN) > all {
        return None;
    }

    let mut frames: Vec<i64> = parts
        .iter()
        .flat_map(|part| [part.start, part.end])
        .collect();
    let chapters = super::cut_frames(project, path).into_iter();
    frames.extend(chapters.filter_map(|frame| i64::try_from(frame).ok()));
    frames.sort_unstable();
    frames.dedup();
    // (Film takes the GOP nearest to where it is cut.)
    let starts_one = |frame: &i64| {
        gops.film || *frame >= gops.frames || gops.starts.binary_search(frame).is_ok()
    };
    let in_one = |frame: &i64| {
        long.iter()
            .any(|gop| gop.start < *frame && *frame < gop.end)
    };
    if !frames
        .iter()
        .all(|frame| starts_one(frame) || in_one(frame))
    {
        return None;
    }
    let marks = frames.into_iter();
    let marks = marks.filter(|frame| {
        *frame < gops.frames && (in_one(frame) || long.iter().any(|gop| gop.end == *frame))
    });
    let few = Few {
        marks: marks.collect(),
        gops: long,
        played: (anew, all),
    };
    (super::has_whole_frames(path, standard) && can_be_taken_apart(path, standard)).then_some(few)
}

/// Whether the pictures of the GOPs of the elementary stream at `path` that are longer than a DVD of `standard` allows can be
/// told one by one, and those of the GOPs beside them: later ones may be fields coded as pictures. (A container's are not
/// looked at: what cannot be taken apart there stays as it is.)
fn can_be_taken_apart(path: &Path, standard: VideoStandard) -> bool {
    /// With more of them they are read as they are converted.
    const LOOKED_AT: usize = 1000;
    static KNOWN: Answers<bool, bool> = Answers::new();
    let look = || {
        let groups = disccraft_transcode::groups(path)?;
        if groups.offsets.is_empty() {
            return Some(true);
        }
        let stream = Stream::open(path, &groups).ok()?;
        let lengths = groups.lengths().enumerate();
        let long = lengths.filter(|(_, fields)| *fields > LongGop::most(standard));
        let told = |gop: usize| {
            gop >= groups.offsets.len() || stream.gop(gop).is_ok_and(|gop| Gop::of(&gop).is_some())
        };
        let mut long = long.take(LOOKED_AT);
        Some(long.all(|(gop, _)| {
            told(gop.saturating_sub(1)) && told(gop) && told(gop.saturating_add(1))
        }))
    };
    let is_pal = standard == VideoStandard::Pal;
    KNOWN.of(path, is_pal, look).unwrap_or(false)
}

/// The part of what the titles of `project` play of the video at `path` that is converted where the rest goes on the disc as
/// it is.
pub(super) fn part_anew(project: &Project, path: &Path) -> f64 {
    few(project, path).map_or(0.0, |few| {
        // `as`: far inside the range; no more than a quarter.
        few.played.0 as f64 / few.played.1.max(1) as f64
    })
}

/// The frames of the video at `path` a clip can be cut on and a chapter can be at besides those its GOPs start on: those of
/// the GOPs that are converted.
#[must_use]
pub fn frames_anew(project: &Project, path: &Path) -> Vec<i64> {
    let few = few(project, path).unwrap_or_default();
    few.gops
        .into_iter()
        .flat_map(|gop| gop.start.saturating_add(1)..gop.end)
        .collect()
}

/// GOPs in a row that are converted.
struct Run {
    /// Which of the stream's.
    gops: Range<usize>,
    /// Their pictures that are coded anew as they are shown, with those that the GOP after them shows before its first
    /// one: those after the [`Head`].
    shown: Vec<Shown>,
    /// Which of these start a GOP.
    starts: Vec<usize>,
    /// The bytes they are to take.
    bytes: u64,
    /// Those that they may take where they are sent in time ([`MORE`]): what all of them would take, but for those of the
    /// [`Head`], which takes no more than it did.
    room: u64,
    /// The first pictures of the first GOP, which go on the disc as they are.
    head: Option<Head>,
}

/// The first pictures of a GOP that is too long, up to the one before an I or a P picture in it, which go on the disc as
/// they are, the GOP ending with them; those after them are coded anew from an I picture (M6.1235). They are the first ones
/// both in the order they are coded and in the order they are shown: pictures of the file's that are not coded twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    /// How many there are.
    pictures: usize,
    /// Their bytes, with the headers in front of them.
    bytes: usize,
    /// The fields they are shown for.
    fields: i64,
}

/// The [`Head`] of the GOP `gop` (its bytes from its headers on), shown as `shown` says: the longest one of no more than
/// `most` fields with none of `marks` (in fields from its first picture shown) inside it, where a GOP is to start. `like`:
/// the sequence header that holds there. `None` when it has none.
fn head(gop: &[u8], shown: &[Shown], (marks, most): (&[i64], i64), like: &[u8]) -> Option<Head> {
    let coded = pictures(gop, like)?;
    if coded.len() != shown.len() {
        return None;
    }
    let mut fields = 0_i64;
    let (mut bytes, mut last_shown) = (0_usize, None);
    let mut found = None;
    for (count, picture) in coded.iter().enumerate() {
        // Those before an I or a P picture, when they are the first ones shown too (no B picture after them is shown
        // before them).
        let marked = marks.iter().any(|mark| (1..fields).contains(mark));
        if count > 0
            && picture.kind != PictureType::B
            && last_shown == Some(count.saturating_sub(1))
            && fields <= most
            && !marked
        {
            found = Some(Head {
                pictures: count,
                bytes,
                fields,
            });
        }
        let at = usize::from(picture.temporal_reference);
        last_shown = last_shown.max(Some(at));
        fields = fields.saturating_add(shown.get(at).map_or(2, |picture| picture.fields()));
        bytes = bytes.saturating_add(picture.len);
    }
    found
}

/// The video about a run, its pictures as the multiplexer takes them (M6.1233).
struct Around {
    /// Those before it, of the video made so far.
    before: Vec<Picture>,
    /// The file's from its first GOP on: of its GOPs, the one after them, and more.
    was: Vec<Picture>,
    /// Where in `was` its GOPs end, and the one after them.
    ends: (usize, usize),
    /// `was` goes on to the end of the video.
    to_the_end: bool,
}

impl Around {
    /// Whether the run's pictures `made` coded anew, with the GOP after them, `next`, when it does not go on as it is, are
    /// sent in time where the file's were ([`Beside::keeps_up`]). `like`: the stream's sequence header there.
    fn fits(&self, beside: Beside, (made, next): (&[u8], Option<&[u8]>), like: &[u8]) -> bool {
        let Some(made) = pictures(made, like) else {
            return false;
        };
        let (gops_end, next_end) = self.ends;
        let next = match next {
            Some(next) => pictures(next, like),
            None => self.was.get(gops_end..next_end).map(<[Picture]>::to_vec),
        };
        let (Some(next), Some(rest)) = (next, self.was.get(next_end..)) else {
            return false;
        };
        let start = self.before.len();
        let end = start.saturating_add(made.len());
        let was = [self.before.as_slice(), &self.was].concat();
        let is = [self.before.as_slice(), &made, &next, rest].concat();
        beside.keeps_up((&was, &is), start..end, self.to_the_end)
    }
}

/// The pictures of `data`, of a stream from a GOP on (an open one too), in decoding order: `like` is the sequence header
/// that holds there, for where it has none of its own. `None` when they cannot be told.
fn pictures(data: &[u8], like: &[u8]) -> Option<Vec<Picture>> {
    let parse = |data: &[u8]| parse_cut_video_reader(data, START_DTS).ok();
    if data.starts_with(&[0, 0, 1, 0xB3]) {
        return parse(data).map(|video| video.pictures);
    }
    let mut pictures = parse(&[like, data].concat())?.pictures;
    if let Some(first) = pictures.first_mut() {
        first.len = first.len.saturating_sub(like.len());
    }
    Some(pictures)
}

/// The bytes `bytes` of `file`, the one at `path`.
fn read(mut file: &File, path: &Path, bytes: Range<u64>) -> Result<Vec<u8>, DvdError> {
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(bytes.start))
        .and_then(|_| {
            let length = bytes.end.saturating_sub(bytes.start);
            file.take(length).read_to_end(&mut data)
        })
        .map_err(|error| crate::io_error(path, error))?;
    Ok(data)
}

/// What a stream is made of.
struct Stream<'a> {
    path: &'a Path,
    file: File,
    groups: &'a Groups,
    /// Where its pictures end.
    end: u64,
}

impl<'a> Stream<'a> {
    fn open(path: &'a Path, groups: &'a Groups) -> Result<Self, DvdError> {
        let io = |error| crate::io_error(path, error);
        let mut file = File::open(path).map_err(io)?;
        let mut end = file.metadata().map_err(io)?.len();
        if end >= 4 {
            let mut tail = [0; 4];
            let _ = file
                .seek(SeekFrom::Start(end.saturating_sub(4)))
                .map_err(io)?;
            file.read_exact(&mut tail).map_err(io)?;
            if tail == END {
                end = end.saturating_sub(4);
            }
        }
        Ok(Self {
            path,
            file,
            groups,
            end,
        })
    }

    fn read(&self, bytes: Range<u64>) -> Result<Vec<u8>, DvdError> {
        read(&self.file, self.path, bytes)
    }

    /// Where the headers of GOP `gop` start, a sequence header or its group header; the end after the last one.
    fn start(&self, gop: usize) -> Result<u64, DvdError> {
        /// More than a sequence header with both matrices, its extensions and user data.
        const HEADERS: u64 = 4096;
        let Some(&group) = self.groups.offsets.get(gop) else {
            return Ok(self.end);
        };
        if gop == 0 {
            return Ok(0);
        }
        let from = group.saturating_sub(HEADERS);
        let before = self.read(from..group)?;
        let mut header = None;
        for (at, code) in before.windows(4).enumerate() {
            match code {
                // (A picture, its slices: what is before them is of the GOP before.)
                [0, 0, 1, 0x00..=0xAF] => header = None,
                [0, 0, 1, 0xB3] => header = header.or(u64::try_from(at).ok()),
                _ => {}
            }
        }
        Ok(header.map_or(group, |at| from.saturating_add(at)))
    }

    /// The bytes of GOP `gop` with its headers, without a sequence end code behind it.
    fn gop(&self, gop: usize) -> Result<Vec<u8>, DvdError> {
        let mut data = self.read(self.start(gop)?..self.start(gop.saturating_add(1))?)?;
        let last = data.iter().rposition(|byte| *byte != 0);
        let end = last.and_then(|last| last.checked_sub(END.len() - 1));
        if let Some(end) =
            end.filter(|end| data.get(*end..).is_some_and(|rest| rest.starts_with(&END)))
        {
            data.truncate(end);
        }
        Ok(data)
    }

    /// The sequence header with its extensions that holds for GOP `gop`: its own, or the last one before it.
    fn header(&self, gop: usize) -> Result<Vec<u8>, DvdError> {
        for gop in (0..=gop).rev() {
            let group = self.groups.offsets.get(gop).copied().unwrap_or(0);
            let start = self.start(gop)?;
            if start < group {
                let mut header = self.read(start..group)?;
                // (A file may start with zero bytes.)
                let from = header.windows(4).position(|code| code == [0, 0, 1, 0xB3]);
                if let Some(from) = from {
                    let _ = header.drain(..from).count();
                    return Ok(header);
                }
            }
        }
        Err(DvdError::Invalid(format!(
            "{}: no sequence header",
            self.path.display()
        )))
    }
}

/// The video stream `stream`, that of the video at `path` as it goes on the disc, with the GOPs converted that are too long
/// ([`few`]): a file in `cache_dir`, or `stream` itself when there are none. `most`: the most bits a second its video may
/// take, and what goes on the disc `beside` it. `progress`: how much of it is done.
///
/// # Errors
///
/// As a conversion.
pub(super) fn converted(
    project: &Project,
    (path, stream): (&Path, PathBuf),
    (most, beside): (u32, Beside),
    cache_dir: &Path,
    progress: &mut dyn FnMut(f32),
) -> Result<PathBuf, DvdError> {
    let Some(few) = few(project, path) else {
        return Ok(stream);
    };
    let io = |error: std::io::Error| crate::io_error(cache_dir, error);
    let metadata = std::fs::metadata(&stream).map_err(|error| crate::io_error(&stream, error))?;
    let (secs, nanos) = super::modified_time(&metadata)?;
    let what = format!(
        "gops anew 3:{}:{}:{secs}:{nanos}:{:?}:{:?}:{most}:{}:{}:{}",
        super::absolute_path_string(&stream),
        metadata.len(),
        few.gops,
        few.marks,
        beside.sound,
        beside.subtitles,
        super::CACHE_VERSION,
    );
    let key = format!("{:016x}", fnv1a64(what.as_bytes(), FNV_OFFSET));
    let made = crate::cache::file(cache_dir, &format!("{key}.anew.m2v"));
    if made.is_file() {
        return Ok(made);
    }
    std::fs::create_dir_all(cache_dir).map_err(io)?;
    let mut files = Vec::new();
    let mut file = |name: &str| {
        let number = super::part_tag();
        let path = crate::cache::file(cache_dir, &format!("{key}.anew.{number}.{name}"));
        files.push(path.clone());
        path
    };
    let written = Conversion {
        standard: project.settings.standard,
        most,
        beside,
        room: crate::source::built_input_bytes(project),
    }
    .write(&stream, &few, &mut file, progress)
    .and_then(|done| match done {
        Some(part) => disccraft_project::finish_cached(&part, &made)
            .map_err(|error| crate::io_error(&made, error))
            .map(|()| made),
        None => Ok(stream.clone()),
    });
    for file in files {
        let _ = std::fs::remove_file(file);
    }
    written
}

/// How the GOPs are converted.
struct Conversion {
    standard: VideoStandard,
    /// The most bits a second.
    most: u32,
    beside: Beside,
    /// M6.1701: the most bytes of the video it writes ([`crate::source::built_input_bytes`]).
    room: u64,
}

impl Conversion {
    /// [`converted`] into one of the files `file` names. `None` when none of the GOPs can be taken apart (fields coded as
    /// pictures): they stay as they are.
    fn write(
        &self,
        path: &Path,
        few: &Few,
        file: &mut dyn FnMut(&str) -> PathBuf,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Option<PathBuf>, DvdError> {
        let groups = disccraft_transcode::groups(path).ok_or_else(|| {
            DvdError::Invalid(format!("{}: its GOPs cannot be read", path.display()))
        })?;
        let stream = Stream::open(path, &groups)?;
        let runs = self.runs(&stream, few)?;
        if runs.is_empty() {
            return Ok(None);
        }
        let (joined, mended) = (file("part"), file("part"));
        let io = |error: std::io::Error| crate::io_error(&joined, error);
        let mut out = BufWriter::with_capacity(1 << 20, File::create(&joined).map_err(io)?);
        let written = File::open(&joined).map_err(io)?;
        let mut pieces: Vec<Piece> = Vec::new();
        let mut anew: Vec<(usize, &Run, Vec<u8>)> = Vec::new();
        // Where the GOP `from_gop` of the stream is, that the rest is copied from.
        let (mut at, mut from, mut from_gop) = (0_u64, 0_u64, 0_usize);
        let all = runs.len().saturating_add(1);
        for (number, run) in runs.iter().enumerate() {
            if disccraft_transcode::stop_requested() {
                return Err(super::transcode_error(path, &TranscodeError::Stopped));
            }
            // `as`: a file has few of them.
            progress(number as f32 / all as f32);
            let start = stream.start(run.gops.start)?;
            let copy_at = at;
            // (With the head of their first GOP.)
            let kept = run
                .head
                .map_or(0, |head| u64::try_from(head.bytes).unwrap_or(u64::MAX));
            let copied = copy(&stream, from..start.saturating_add(kept), &mut out)?;
            if copied > 0 {
                pieces.push(piece(&mut at, copied, None));
            }
            let like = stream.header(run.gops.start)?;
            let source = file("m2v");
            // The GOP after them, closed, and with a header of its own: the quantiser matrices are others here.
            let after = stream.start(run.gops.end)?;
            let next = match after < stream.end {
                true => self.after(&stream, run)?,
                false => (None, after),
            };
            // What is before them in the video made so far: from the GOP of the file that much earlier, or the last of
            // those made before them.
            out.flush().map_err(io)?;
            let earlier = self.fields(AROUND);
            let befores = stream.groups.before.get(from_gop..run.gops.start);
            let skipped = befores.unwrap_or_default().partition_point(|before| {
                let first = stream.groups.before.get(run.gops.start).copied();
                first.unwrap_or(0).saturating_sub(*before) > earlier
            });
            let made_last = anew.last().and_then(|(piece, _, _)| pieces.get(*piece));
            let back = match (skipped, made_last) {
                (0, Some(made)) => made.bytes.start,
                _ => {
                    let gop = stream.start(from_gop.saturating_add(skipped))?;
                    copy_at.saturating_add(gop.saturating_sub(from))
                }
            };
            let before = read(&written, &joined, back..at)?;
            let around = self.around(&stream, run, (&before, &like));
            let next_data = next.0.as_deref();
            let around = around.as_ref().map(|around| (around, next_data));
            let (data, options, first) = self.encoded(&stream, run, (&source, &like), around)?;
            out.write_all(&data).map_err(io)?;
            let made = Made {
                input: source,
                options,
                first,
            };
            let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
            anew.push((pieces.len(), run, like));
            pieces.push(piece(&mut at, length, Some(made)));
            (from, from_gop) = (after, run.gops.end);
            if let (Some(next), after) = next {
                out.write_all(&next).map_err(io)?;
                let length = u64::try_from(next.len()).unwrap_or(u64::MAX);
                pieces.push(piece(&mut at, length, None));
                (from, from_gop) = (after, run.gops.end.saturating_add(1));
            }
        }
        let copied = copy(&stream, from..u64::MAX, &mut out)?;
        if copied > 0 {
            pieces.push(piece(&mut at, copied, None));
        }
        out.flush().map_err(io)?;
        drop(out);

        let mut done = |fraction: f32| progress((all as f32 - 1.0 + fraction) / all as f32);
        joins::mend(
            &joined,
            &mut pieces,
            (self.beside, self.room),
            &mended,
            &mut done,
        )?;
        // (Those that were made once more.)
        let io = |error: std::io::Error| crate::io_error(&mended, error);
        let mut file = File::options()
            .read(true)
            .write(true)
            .open(&mended)
            .map_err(io)?;
        for (piece, run, like) in anew {
            let Some(bytes) = pieces.get(piece).map(|piece| piece.bytes.clone()) else {
                continue;
            };
            let length = bytes.end.saturating_sub(bytes.start);
            let mut data = Vec::new();
            let _ = file.seek(SeekFrom::Start(bytes.start)).map_err(io)?;
            let _ = (&mut file)
                .take(length)
                .read_to_end(&mut data)
                .map_err(io)?;
            show_as(&mut data, &run.shown, &like).ok_or_else(|| wrong(path))?;
            let _ = file.seek(SeekFrom::Start(bytes.start)).map_err(io)?;
            file.write_all(&data).map_err(io)?;
        }
        Ok(Some(mended))
    }
}

/// What cannot be: the GOPs were looked at before.
fn wrong(path: &Path) -> DvdError {
    DvdError::Invalid(format!(
        "{}: its pictures cannot be coded anew",
        path.display()
    ))
}

/// The first GOP of a video, an open one, closed: its I picture in the place of those before it.
fn closed(gop: &[u8]) -> Option<Vec<u8>> {
    let start = close_start(gop, true)?;
    let mut data = gop.to_vec();
    data.get_mut(..start.len())?.copy_from_slice(&start);
    Some(data)
}

/// The next `length` bytes of a video, from `at` on.
fn piece(at: &mut u64, length: u64, made: Option<Made>) -> Piece {
    let start = *at;
    *at = start.saturating_add(length);
    Piece {
        bytes: start..*at,
        made,
        film: None,
    }
}

/// Writes `bytes` of `stream`, up to its end, to `out`; says how many there were.
fn copy(stream: &Stream<'_>, bytes: Range<u64>, out: &mut impl Write) -> Result<u64, DvdError> {
    let mut file = &stream.file;
    let length = bytes.end.min(stream.end).saturating_sub(bytes.start);
    file.seek(SeekFrom::Start(bytes.start))
        .and_then(|_| std::io::copy(&mut file.take(length), out))
        .map_err(|error| crate::io_error(stream.path, error))
}

impl Conversion {
    /// The GOPs of `stream` that are converted, those in a row together.
    fn runs(&self, stream: &Stream<'_>, few: &Few) -> Result<Vec<Run>, DvdError> {
        let most = LongGop::most(self.standard);
        // (Told by their places: a container's index has them a frame off where fields are left over.)
        let lengths = stream.groups.before.iter().zip(stream.groups.lengths());
        let is_long: Vec<bool> = lengths
            .map(|(before, fields)| {
                let middle = before.saturating_add(fields / 2) / 2;
                fields > most && few.gops.iter().any(|gop| gop.contains(&middle))
            })
            .collect();
        let mut runs: Vec<Run> = Vec::new();
        for first in 0..is_long.len() {
            let after = runs.last().map_or(0, |run| run.gops.end);
            if first >= after
                && is_long.get(first) == Some(&true)
                && let Some(run) = self.run(stream, few, (first, &is_long))?
            {
                runs.push(run);
            }
        }
        Ok(runs)
    }

    /// The GOPs of `stream` from `first` on, which is too long as `is_long` says. `None` when they cannot be taken apart.
    fn run(
        &self,
        stream: &Stream<'_>,
        few: &Few,
        (first, is_long): (usize, &[bool]),
    ) -> Result<Option<Run>, DvdError> {
        let starts = &stream.groups.before;
        let found = |gop: usize| -> Result<Option<(Gop, u64)>, DvdError> {
            let data = stream.gop(gop)?;
            let length = u64::try_from(data.len()).unwrap_or(u64::MAX);
            Ok(Gop::of(&data).map(|gop| (gop, length)))
        };
        let Some((gop, mut bytes)) = found(first)? else {
            return Ok(None);
        };
        // (Its first pictures are decoded from the GOP before.)
        if gop.leading > 0 {
            let decoded = match first.checked_sub(1) {
                Some(before) => found(before)?.is_some(),
                None => closed(&stream.gop(0)?).is_some(),
            };
            if !decoded {
                return Ok(None);
            }
        }
        let intra = u64::try_from(gop.first_bytes).unwrap_or(u64::MAX);
        let mut shown = gop.shown.clone();
        let mut end = first.saturating_add(1);
        while let Some(start) = starts.get(end) {
            let Some((next, length)) = found(end)? else {
                return Ok(None);
            };
            let is_long = is_long.get(end) == Some(&true);
            // (A title is cut, or has a chapter, at a GOP whose first pictures need the one before it.)
            let is_marked = few.marks.contains(&(start / 2 + start % 2));
            if !is_long && (next.leading == 0 || !is_marked) {
                shown.extend(next.shown.into_iter().take(next.leading));
                break;
            }
            bytes = bytes.saturating_add(length);
            shown.extend(next.shown);
            end = end.saturating_add(1);
        }
        let before = starts.get(first).copied().unwrap_or(0);
        let marks = few.marks.iter();
        let marks: Vec<i64> = marks
            .map(|frame| frame.saturating_mul(2).saturating_sub(before))
            .collect();
        let most = LongGop::most(self.standard);
        // (The start of the video is closed as it is coded anew.)
        let head = match first > 0 || gop.leading == 0 {
            true => {
                let like = stream.header(first)?;
                head(&stream.gop(first)?, &gop.shown, (&marks, most), &like)
            }
            false => None,
        };
        // As many bytes as they took, and those of the I pictures they have more now (all of them after a head); a quarter
        // more, for what is lost each time pictures are coded.
        let had = end.saturating_sub(first);
        let taking = |starts: &[usize], had: usize, bytes: u64| {
            let more = starts.len().saturating_add(1).saturating_sub(had);
            let bytes =
                bytes.saturating_add(u64::try_from(more).unwrap_or(0).saturating_mul(intra));
            bytes.saturating_add(bytes / 4)
        };
        let all = taking(&gop_starts(&shown, marks.iter().copied(), most), had, bytes);
        let Some(head) = head else {
            return Ok(Some(Run {
                gops: first..end,
                starts: gop_starts(&shown, marks.into_iter(), most),
                shown,
                bytes: all,
                room: all,
                head: None,
            }));
        };
        let shown: Vec<Shown> = shown.get(head.pictures..).unwrap_or_default().to_vec();
        let marks = marks.iter().map(|mark| mark.saturating_sub(head.fields));
        let starts = gop_starts(&shown, marks, most);
        let kept = u64::try_from(head.bytes).unwrap_or(u64::MAX);
        let after_head = taking(&starts, had.saturating_sub(1), bytes.saturating_sub(kept));
        Ok(Some(Run {
            gops: first..end,
            bytes: after_head,
            room: all.saturating_sub(kept).max(after_head),
            shown,
            starts,
            head: Some(head),
        }))
    }

    /// The pictures of `run` coded anew, shown as they were ([`show_as`] of the stream's header `like`), with the options
    /// they were coded with and the number of the first one in `source`, the stream made here of what they are decoded from.
    /// `around`: the video about them, and the GOP after them as it goes on the disc when it does not as it is; with it
    /// they take more where they are sent in time all the same ([`MORE`]).
    fn encoded(
        &self,
        stream: &Stream<'_>,
        run: &Run,
        (source, like): (&Path, &[u8]),
        around: Option<(&Around, Option<&[u8]>)>,
    ) -> Result<(Vec<u8>, TranscodeOptions, u64), DvdError> {
        let bad = || wrong(stream.path);
        let repeats = run.shown.iter().any(|picture| picture.repeats);
        let mut gops: Vec<Vec<u8>> = Vec::new();
        for gop in run.gops.clone() {
            gops.push(stream.gop(gop)?);
        }
        let mut first = 0;
        let opening = gops.first_mut().ok_or_else(bad)?;
        if Gop::of(opening).ok_or_else(bad)?.leading > 0 {
            if let Some(before) = run.gops.start.checked_sub(1) {
                let mut data = stream.gop(before)?;
                let gop = Gop::of(&data).ok_or_else(bad)?;
                first = gop.shown.len().saturating_sub(gop.leading);
                if gop.leading > 0 {
                    data = without_leading(&data).ok_or_else(bad)?;
                }
                gops.insert(0, data);
            } else {
                // (The start of the video, as a title that starts there shows it.)
                *opening = closed(opening).ok_or_else(bad)?;
            }
        }
        let header = stream.header(run.gops.start)?;
        if gops
            .first()
            .is_some_and(|gop| !gop.starts_with(&[0, 0, 1, 0xB3]))
        {
            gops.insert(0, header.clone());
            let start: Vec<u8> = gops.drain(..2).flatten().collect();
            gops.insert(0, start);
        }
        // (The pictures shown before the first one of the GOP after them.)
        if run.gops.end < stream.groups.offsets.len() {
            gops.push(stream.gop(run.gops.end)?);
        }
        let mut data = Vec::new();
        for gop in &gops {
            data.extend(one_frame_each(gop, repeats).ok_or_else(bad)?);
        }
        data.extend(END);
        std::fs::write(source, &data).map_err(|error| crate::io_error(source, error))?;

        // (After the head of the first GOP.)
        let first = first.saturating_add(run.head.map_or(0, |head| head.pictures));
        let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
        let place = |picture: &usize| number(first.saturating_add(*picture));
        let mut options = TranscodeOptions {
            standard: super::transcode_standard(self.standard),
            max_bitrate: self.most,
            // aspect_ratio_information: 3 is 16:9.
            wide: header.get(7).is_some_and(|byte| byte >> 4 == 3),
            gop_starts: run.starts.iter().map(place).collect(),
            mode: RateMode::Vbr2Pass,
            ..TranscodeOptions::default()
        };
        let rate = joins::bit_rate(run.bytes, run.shown.len(), &options);
        let pictures = number(first)..number(first.saturating_add(run.shown.len()));
        let shown = |mut data: Vec<u8>| -> Result<Vec<u8>, DvdError> {
            show_as(&mut data, &run.shown, like).ok_or_else(bad)?;
            Ok(data)
        };
        if let Some((around, next)) = around {
            // From what can have come of them when the first is decoded: the buffer may not be full there.
            let buffer = self.beside.buffer_after(&around.before, self.most);
            let mut tried = None;
            let room = joins::bit_rate(run.room, run.shown.len(), &options);
            for share in MORE {
                // (No more than the highest rate.)
                let more = u64::from(room).saturating_mul(share) / 100;
                let more = u32::try_from(more).unwrap_or(u32::MAX).min(self.most);
                if more <= rate || tried == Some(more) {
                    continue;
                }
                tried = Some(more);
                options.video_bitrate = more;
                let data = match transcode_pictures(source, pictures.clone(), &options, buffer) {
                    Ok(data) => shown(data)?,
                    Err(TranscodeError::Encode(_)) => continue,
                    Err(error) => return Err(super::transcode_error(stream.path, &error)),
                };
                if around.fits(self.beside, (&data, next), like) {
                    return Ok((data, options, pictures.start));
                }
            }
        }
        options.video_bitrate = rate;
        loop {
            match transcode_pictures(source, pictures.clone(), &options, None) {
                Ok(data) => return Ok((shown(data)?, options, pictures.start)),
                // (They cannot be coded so small.)
                Err(TranscodeError::Encode(_)) if options.video_bitrate < self.most => {
                    options.video_bitrate = options.video_bitrate.saturating_mul(2).min(self.most);
                }
                Err(error) => return Err(super::transcode_error(stream.path, &error)),
            }
        }
    }

    /// How many fields there are in `seconds`.
    fn fields(&self, seconds: i64) -> i64 {
        let second = match self.standard {
            VideoStandard::Ntsc => 60,
            VideoStandard::Pal => 50,
        };
        seconds.saturating_mul(second)
    }

    /// The video about `run` of `stream` ([`Around`]): `before` it, of the video made so far, from a GOP on; `like`: the
    /// stream's sequence header there. `None` when its pictures cannot be told.
    fn around(
        &self,
        stream: &Stream<'_>,
        run: &Run,
        (before, like): (&[u8], &[u8]),
    ) -> Option<Around> {
        let before = match before.is_empty() {
            true => Vec::new(),
            false => pictures(before, like)?,
        };
        // The file's, up to the GOP that much after them.
        let starts = &stream.groups.before;
        let last = starts
            .get(run.gops.end)
            .copied()
            .unwrap_or(stream.groups.fields);
        let after = starts.get(run.gops.end..).unwrap_or_default();
        let after =
            after.partition_point(|start| start.saturating_sub(last) <= self.fields(AROUND));
        let end = run.gops.end.saturating_add(after.max(1));
        let bytes = stream.start(run.gops.start).ok()?..stream.start(end).ok()?;
        let was = pictures(&stream.read(bytes).ok()?, like)?;
        let gops = was
            .iter()
            .enumerate()
            .filter(|(_, picture)| picture.gop_start);
        let gops: Vec<usize> = gops.map(|(at, _)| at).collect();
        let count = end
            .min(stream.groups.offsets.len())
            .saturating_sub(run.gops.start);
        if gops.len() != count || gops.first() != Some(&0) {
            return None;
        }
        // (The head of the first GOP is in what is before them.)
        let kept = run.head.map_or(0, |head| head.pictures);
        let at = |gop: usize| {
            let at = gops.get(gop).copied().unwrap_or(was.len());
            at.checked_sub(kept)
        };
        let length = run.gops.len();
        let ends = (at(length)?, at(length.saturating_add(1))?);
        let was = was.get(kept..)?.to_vec();
        Some(Around {
            ends,
            to_the_end: end >= stream.groups.offsets.len(),
            before,
            was,
        })
    }

    /// The GOP after `run`, when it does not go on as it is, and where the one after it starts: closed, the pictures shown
    /// before its first one being in `run`, and with a sequence header.
    fn after(&self, stream: &Stream<'_>, run: &Run) -> Result<(Option<Vec<u8>>, u64), DvdError> {
        let gop = run.gops.end;
        let end = stream.start(gop.saturating_add(1))?;
        let mut data = stream.gop(gop)?;
        let found = Gop::of(&data).ok_or_else(|| wrong(stream.path))?;
        if found.leading == 0 && found.group > 0 {
            return Ok((None, end));
        }
        if found.leading > 0 {
            data = without_leading(&data).ok_or_else(|| wrong(stream.path))?;
        }
        if found.group == 0 {
            let mut start = stream.header(gop)?;
            start.append(&mut data);
            data = start;
        }
        Ok((Some(data), end))
    }
}

/// Which of the pictures `shown` start a GOP, besides the first: those at `marks` (in fields from the first one on), and as
/// many between them as it takes for none to be shown for nearly `most` fields.
fn gop_starts(shown: &[Shown], marks: impl Iterator<Item = i64>, most: i64) -> Vec<usize> {
    // The fields before each picture, and all.
    let mut before = vec![0_i64];
    for picture in shown {
        let last = before.last().copied().unwrap_or(0);
        before.push(last.saturating_add(picture.fields()));
    }
    let nearest = |field: i64| {
        let places = before.iter().enumerate();
        places
            .min_by_key(|(_, before)| before.abs_diff(field))
            .map_or(0, |(place, _)| place)
    };
    let mut starts: Vec<usize> = marks.map(nearest).collect();
    starts.extend([0, shown.len()]);
    starts.sort_unstable();
    starts.dedup();
    let mut all = starts.clone();
    for (from, to) in starts.iter().zip(starts.iter().skip(1)) {
        let [from, to] = [from, to].map(|place| before.get(*place).copied().unwrap_or(0));
        let long = to.saturating_sub(from);
        if long > most {
            // (Half a dozen fields less: a picture is shown for up to three.)
            let target = most.saturating_sub(6).max(1);
            let count = long.saturating_add(target).saturating_sub(1) / target;
            all.extend((1..count).map(|part| nearest(from.saturating_add(long * part / count))));
        }
    }
    all.retain(|place| *place > 0 && *place < shown.len());
    all.sort_unstable();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::{Few, converted, few, frames_anew, part_anew};
    use crate::prepare::gops::tests::{packed, playing, video};
    use crate::prepare::joins::Beside;
    use crate::prepare::{LongGop, asset_goes_as_is, file_gops, long_gops};
    use crate::stops::build_stops;
    use disccraft_mpeg2venc::Gop;
    use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, GopStart};
    use disccraft_project::{ClipTrim, DiscKind, Project, VideoStandard};
    use std::error::Error;
    use std::ops::Range;
    use std::path::{Path, PathBuf};

    const ALONE: Beside = Beside {
        sound: 0,
        subtitles: 0,
    };

    /// The GOPs of the stream at `path`, each with its headers.
    fn gops_in(path: &Path) -> Result<Vec<Vec<u8>>, Box<dyn Error>> {
        let groups = disccraft_transcode::groups(path).ok_or("no GOPs")?;
        let stream = super::Stream::open(path, &groups)?;
        let gops = (0..groups.offsets.len()).map(|gop| stream.gop(gop));
        Ok(gops.collect::<Result<_, _>>()?)
    }

    /// A moving picture.
    fn picture(index: usize, height: u16) -> Result<disccraft_mpeg2venc::Frame420, Box<dyn Error>> {
        let lines = usize::from(height);
        let luma = |at: usize| u8::try_from(40 + (at % 720 / 5 + index * 3 + at / 720 / 3) % 150);
        Ok(disccraft_mpeg2venc::Frame420 {
            width: 720,
            height,
            y: (0..720 * lines).map(luma).collect::<Result<_, _>>()?,
            cb: vec![120; 360 * lines / 2],
            cr: vec![130; 360 * lines / 2],
        })
    }

    /// A moving picture with fine detail all over it, which takes all the bits it is given.
    fn busy(index: usize, height: u16) -> Result<disccraft_mpeg2venc::Frame420, Box<dyn Error>> {
        let lines = usize::from(height);
        let luma = |at: usize| {
            let (x, y) = (at % 720 + index * 3, at / 720);
            let hash = (x * 7919 + y * 104_729) ^ (x * y + 12_345);
            let grain = (hash.wrapping_mul(2_654_435_761) >> 13) % 48;
            u8::try_from(60 + (x / 4 + y / 3) % 100 + grain)
        };
        Ok(disccraft_mpeg2venc::Frame420 {
            width: 720,
            height,
            y: (0..720 * lines).map(luma).collect::<Result<_, _>>()?,
            cb: vec![120; 360 * lines / 2],
            cr: vec![130; 360 * lines / 2],
        })
    }

    /// Moving pictures with B pictures in open GOPs of twelve, those numbered `joined` made one with the one before each:
    /// longer than a DVD allows, with I pictures in it, as another encoder may make them.
    fn moving(
        standard: VideoStandard,
        gops: usize,
        joined: &[usize],
        pulldown: bool,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        joined_gops(standard, (gops, joined), pulldown, picture)
    }

    /// [`moving`] of the pictures `picture` makes.
    fn joined_gops(
        standard: VideoStandard,
        (gops, joined): (usize, &[usize]),
        pulldown: bool,
        picture: fn(usize, u16) -> Result<disccraft_mpeg2venc::Frame420, Box<dyn Error>>,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let (coded_as, height) = match standard {
            VideoStandard::Ntsc => (disccraft_mpeg2venc::Standard::Ntsc, 480),
            VideoStandard::Pal => (disccraft_mpeg2venc::Standard::Pal, 576),
        };
        let mut encoder = Encoder::new(EncoderConfig {
            standard: coded_as,
            gop_size: 12,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown,
        })?;
        encoder.set_b_frames(2);
        encoder.set_open_gops(true);
        let mut coded = Vec::new();
        for index in 0..gops * 12 {
            let start = match index {
                0 => GopStart::Closed,
                _ if index % 12 == 0 => GopStart::Open,
                _ => GopStart::Continue,
            };
            coded.extend(encoder.push(&picture(index, height)?, start)?);
        }
        coded.extend(encoder.flush()?);
        let (mut stream, mut gop) = (Vec::new(), 0_usize);
        // How many pictures the GOP has that the next one is joined to.
        let (mut before, mut pictures) = (0_usize, 0_usize);
        for (index, picture) in coded.iter().enumerate() {
            if picture.gop_start && index > 0 {
                gop += 1;
                before = match joined.contains(&gop) {
                    true => before + pictures,
                    false => 0,
                };
                pictures = 0;
            }
            pictures += 1;
            let mut data = picture.data.clone();
            let at = data.windows(4).position(|code| code == [0, 0, 1, 0]);
            let at = at.ok_or("no picture header")?;
            if before > 0 {
                let number = usize::from(data[at + 4]) << 2 | usize::from(data[at + 5] >> 6);
                let number = number + before;
                data[at + 4] = u8::try_from(number >> 2)?;
                data[at + 5] = (data[at + 5] & 0x3F) | (u8::try_from(number & 3)? << 6);
                if picture.gop_start {
                    let _ = data.drain(..at).count();
                }
            }
            stream.extend(data);
        }
        Ok(stream)
    }

    fn convert(project: &Project, path: &Path, cache: &Path) -> Result<PathBuf, Box<dyn Error>> {
        let stream = (path, path.to_path_buf());
        Ok(converted(
            project,
            stream,
            (8_000_000, ALONE),
            cache,
            &mut |_| {},
        )?)
    }

    /// Checks that `made` shows what `path` does, with no GOP longer than a DVD's, and that its GOPs but those in `anew` are
    /// the file's (one that follows those may be closed, and have a sequence header).
    fn check(
        (path, made): (&Path, &Path),
        standard: VideoStandard,
        anew: &[usize],
    ) -> Result<(), Box<dyn Error>> {
        let (old, new) = (gops_in(path)?, gops_in(made)?);
        let shown = |gops: &[Vec<u8>]| -> Option<Vec<disccraft_mpeg2venc::Shown>> {
            let gops = gops.iter().map(|gop| Some(Gop::of(gop)?.shown));
            Some(gops.collect::<Option<Vec<_>>>()?.concat())
        };
        assert!(shown(&old).ok_or("old")? == shown(&new).ok_or("new")?);
        let groups = disccraft_transcode::groups(made).ok_or("no GOPs")?;
        let longest = groups.lengths().max().ok_or("no GOPs")?;
        assert!(longest <= LongGop::most(standard), "{longest}");
        let bytes = new.concat();
        for (number, gop) in old.iter().enumerate() {
            let after = number
                .checked_sub(1)
                .is_some_and(|before| anew.contains(&before));
            let is_in = bytes.windows(gop.len()).any(|place| place == gop);
            assert!(is_in != anew.contains(&number) || after, "GOP {number}");
        }
        // What a sequence header says, up to its matrices, is the same in all of them.
        let said = |gop: &Vec<u8>| gop[4..11].to_vec();
        let first = said(&new[0]);
        assert!(
            new.iter()
                .filter(|gop| gop[3] == 0xB3)
                .all(|gop| said(gop) == first)
        );
        Ok(())
    }

    /// M6.1122: a GOP longer than a DVD allows among others is converted alone; the others go on the disc as they are.
    #[test]
    fn a_long_gop_alone_is_converted() -> Result<(), Box<dyn Error>> {
        use VideoStandard::{Ntsc, Pal};
        let dir = disccraft_test_support::TempDir::new("gops-anew")?;
        for (standard, gops, pulldown, long, gone) in [
            (Ntsc, [15, 15, 15, 15, 25, 15, 15, 15], false, 60..85, 4),
            (Ntsc, [30, 15, 15, 15, 15, 15, 15, 15], false, 0..30, 0),
            (Ntsc, [15, 15, 15, 15, 15, 15, 15, 30], false, 105..135, 7),
            (Pal, [12, 12, 12, 12, 12, 24, 12, 12], false, 60..84, 5),
            // Film, whose 24 pictures are shown for 60 fields.
            (Ntsc, [12, 12, 12, 12, 24, 12, 12, 12], true, 60..90, 4),
        ] {
            let what = format!("{standard:?} {long:?}");
            let path = dir.path().join(format!("{standard:?}{}.m2v", long.start));
            std::fs::write(&path, video(standard, &gops, pulldown)?)?;
            let (project, asset, _) = playing(&path, standard)?;
            assert!(asset_goes_as_is(&project, asset), "{what}");
            assert_eq!(long_gops(&project), [], "{what}");
            assert_eq!(build_stops(&project), [], "{what}");
            let found = few(&project, &path).ok_or("not few")?;
            assert_eq!((&found.gops, &found.marks), (&vec![long.clone()], &vec![]));
            let frames: Vec<i64> = (long.start + 1..long.end).collect();
            assert_eq!(frames_anew(&project, &path), frames, "{what}");
            let part = part_anew(&project, &path);
            assert!((0.1..=0.25).contains(&part), "{what} {part}");
            let made = convert(&project, &path, dir.path())?;
            check((&path, &made), standard, &[gone])?;
            // Made once.
            assert_eq!(convert(&project, &path, dir.path())?, made);
        }
        Ok(())
    }

    /// M6.1233: a long GOP of a busy picture is coded anew in more than the bytes it is given (a quarter more than it took,
    /// and its new I pictures) where the multiplexer sends it in time all the same; not where the sound beside it leaves
    /// no room. (M6.1235: those after its head, which goes as it is.)
    #[test]
    fn a_long_gop_takes_more_where_the_buffer_holds_it() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("gops-anew-more")?;
        let standard = VideoStandard::Pal;
        let path = dir.path().join("busy.m2v");
        std::fs::write(&path, joined_gops(standard, (12, &[8]), false, busy)?)?;
        let (project, _, _) = playing(&path, standard)?;
        let gops = gops_in(&path)?;
        let long = u64::try_from(gops[7].len())?;
        let was = std::fs::metadata(&path)?.len();
        let mut grown = Vec::new();
        for (name, sound) in [("room", 0), ("full", 6_000_000)] {
            let cache = dir.path().join(name);
            let beside = Beside {
                sound,
                subtitles: 0,
            };
            let stream = (path.as_path(), path.clone());
            let made = converted(&project, stream, (8_000_000, beside), &cache, &mut |_| {})?;
            check((&path, &made), standard, &[7])?;
            let is = std::fs::metadata(&made)?.len();
            grown.push(is.saturating_sub(was) * 100 / long);
        }
        assert!(grown[0] >= 40, "{grown:?}");
        assert!(grown[1] <= 25, "{grown:?}");
        Ok(())
    }

    /// M6.1235: the first pictures of a long GOP go on the disc as they are, up to the one before an I or a P picture, as
    /// many as a GOP of a DVD shows; and up to a chapter in them, where a GOP starts. The others are coded anew.
    #[test]
    fn the_head_of_a_long_gop_goes_as_it_is() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("gops-anew-head")?;
        let standard = VideoStandard::Pal;
        let path = dir.path().join("busy.m2v");
        std::fs::write(&path, joined_gops(standard, (12, &[8]), false, busy)?)?;
        let (mut project, _, timeline) = playing(&path, standard)?;
        let gops = gops_in(&path)?;
        let long = &gops[7];
        // The bytes of its first pictures in the order they are coded.
        let coded = super::pictures(long, &[]).ok_or("no pictures")?;
        let head = |count: usize| {
            &long[..coded[..count]
                .iter()
                .map(|picture| picture.len)
                .sum::<usize>()]
        };
        let has = |data: &[u8], part: &[u8]| data.windows(part.len()).any(|place| place == part);
        let start = few(&project, &path).ok_or("not few")?.gops[0].start;
        // Fifteen frames: the two pictures before its I picture, and up to the I picture of the GOP that was joined to it.
        // With a chapter nine frames in, up to the P picture before it; seven frames in, up to the P picture before that.
        for (chapter, kept) in [(None, 15), (Some(start + 9), 9), (Some(start + 7), 6)] {
            if let Some(frame) = chapter {
                let at = project.settings.frame_rate().tick_of(frame);
                let _ = project.add_chapter(timeline, at, None)?;
            }
            let made = convert(&project, &path, dir.path())?;
            check((&path, &made), standard, &[7])?;
            let data = std::fs::read(&made)?;
            assert!(has(&data, head(kept)), "{chapter:?}");
            assert!(!has(&data, head(kept + 1)), "{chapter:?}");
            if let Some(frame) = chapter {
                let starts = file_gops(&made, standard).ok_or("no GOPs")?.starts;
                assert!(starts.contains(&frame), "{starts:?}");
            }
        }
        Ok(())
    }

    /// M6.1122: where the GOPs are open, the pictures shown before the first one of the next are coded with the long one, and
    /// those before its own first one are decoded from the GOP before; a chapter in one, and a clip that starts or ends in
    /// it, have a GOP there. The pictures are the same ones.
    #[test]
    fn a_long_open_gop_is_converted_and_cut_anywhere() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("gops-anew-open")?;
        for (standard, pulldown) in [
            (VideoStandard::Ntsc, false),
            (VideoStandard::Ntsc, true),
            (VideoStandard::Pal, false),
        ] {
            let path = dir.path().join(format!("{standard:?}{pulldown}.m2v"));
            std::fs::write(&path, moving(standard, 12, &[8], pulldown)?)?;
            let (mut project, asset, timeline) = playing(&path, standard)?;
            assert!(asset_goes_as_is(&project, asset));
            let long = few(&project, &path).ok_or("not few")?.gops;
            let gops = file_gops(&path, standard).ok_or("no GOPs")?;
            let Range { start, end } = long.first().ok_or("none")?.clone();
            assert_eq!(gops.starts[7..9], [start, end]);
            let made = convert(&project, &path, dir.path())?;
            check((&path, &made), standard, &[7])?;
            // Each picture as it was, but for being coded once more. (Those of the stream with all of its group headers:
            // they are the same, and the monitor's reader finds its place by them.)
            let plain = dir.path().join("plain.m2v");
            std::fs::write(&plain, moving(standard, 12, &[], pulldown)?)?;
            let rate = project.settings.frame_rate();
            for frame in [
                start - 2,
                start,
                start + 1,
                start + 9,
                end - 1,
                end,
                end + 1,
                end + 8,
            ] {
                let time = rate.tick_of(frame).seconds() + 0.01;
                let (_, _, was) = disccraft_transcode::frame_at(&plain, time)?;
                let (_, _, is) = disccraft_transcode::frame_at(&made, time)?;
                let off: u64 = was
                    .iter()
                    .zip(&is)
                    .map(|(a, b)| u64::from(a.abs_diff(*b)))
                    .sum();
                let off = off as f64 / was.len() as f64;
                assert!(off < 2.5, "{standard:?} {pulldown} {frame}: {off}");
            }
            if pulldown {
                continue;
            }

            let cut = end - 5;
            let trims = |from: i64, to: Option<i64>| -> Result<Vec<ClipTrim>, Box<dyn Error>> {
                Ok(vec![ClipTrim {
                    start: u32::try_from(from)?,
                    end: to.map(u32::try_from).transpose()?,
                }])
            };
            for (trim, marks) in [
                (trims(cut, None)?, vec![cut]),
                (trims(0, Some(cut))?, vec![cut]),
                (trims(0, Some(end))?, vec![end]),
                (trims(start, Some(end))?, vec![]),
            ] {
                let found = project.timeline_mut(timeline).ok_or("no timeline")?;
                found.video_trims.clone_from(&trim);
                let found = few(&project, &path);
                if trim[0].start > 0 && trim[0].end.is_some() {
                    // (Little more than the long one plays.)
                    assert_eq!(found, None);
                    continue;
                }
                assert_eq!(found.ok_or("not few")?.marks, marks, "{trim:?}");
                assert_eq!(build_stops(&project), [], "{trim:?}");
                let made = convert(&project, &path, dir.path())?;
                let gops = file_gops(&made, standard).ok_or("no GOPs")?;
                assert!(
                    gops.starts.contains(&marks[0]),
                    "{trim:?} {:?}",
                    gops.starts
                );
                let groups = disccraft_transcode::groups(&made).ok_or("no GOPs")?;
                assert!(groups.lengths().max() <= Some(LongGop::most(standard)));
                // The title's video is the clip alone.
                let dvd = dir.path().join("dvd");
                let cache = dir.path().join("cache");
                let _ = crate::build_video_ts_with(&project, &dvd, &cache, &mut |_, _| {})?;
            }
            // A cut in another GOP: all of it is converted, as before, and cut there.
            let found = project.timeline_mut(timeline).ok_or("no timeline")?;
            found.video_trims = trims(5, None)?;
            assert_eq!(few(&project, &path), None);
            assert!(!asset_goes_as_is(&project, asset));
        }
        Ok(())
    }

    /// M6.1122: no more than a quarter of what plays; on a DVD only, and only of pictures 720 wide. As packed as bare video.
    #[test]
    fn many_long_gops_have_the_video_converted() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("gops-anew-many")?;
        let path = dir.path().join("a.m2v");
        for (gops, few_of_them) in [
            (vec![15, 15, 15, 20, 15], Some(vec![(45, 65)])),
            (vec![15, 15, 15, 21, 15], None),
            (
                vec![15, 15, 15, 15, 20, 20, 15, 15, 15, 15],
                Some(vec![(60, 80), (80, 100)]),
            ),
            (vec![15, 15, 15, 20, 20, 15, 15], None),
        ] {
            std::fs::write(&path, video(VideoStandard::Ntsc, &gops, false)?)?;
            let (project, asset, _) = playing(&path, VideoStandard::Ntsc)?;
            let found = few(&project, &path);
            let found = found.map(|few| few.gops.iter().map(|gop| (gop.start, gop.end)).collect());
            assert_eq!(found, few_of_them, "{gops:?}");
            assert_eq!(asset_goes_as_is(&project, asset), few_of_them.is_some());
        }
        let stream = video(VideoStandard::Ntsc, &[15, 15, 15, 15, 20, 15], false)?;
        std::fs::write(&path, &stream)?;
        let (mut project, _, _) = playing(&path, VideoStandard::Ntsc)?;
        let found = few(&project, &path).ok_or("not few")?;
        project.settings.kind = DiscKind::BluRay;
        assert_eq!(few(&project, &path), None);
        let pack = dir.path().join("a.vob");
        std::fs::write(&pack, packed(&stream, true)?)?;
        let (project, _, _) = playing(&pack, VideoStandard::Ntsc)?;
        assert_eq!(few(&project, &pack), Some(found));
        assert_eq!(Few::default().gops, []);
        Ok(())
    }
}
