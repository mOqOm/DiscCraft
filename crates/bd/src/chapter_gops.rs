//! M6.877: a group of pictures on every chapter of a clip that is encoded for an HD title.
//!
//! A player can only start at an I picture. The encoders start a group each second at most, wherever that is, so "next
//! chapter" started up to a second before the chapter, with the end of the scene before it. An encode with a group on each
//! chapter would have to be made again whenever one of them is moved: hours, for a film. So the clip's encode stays as it
//! is (and in the cache), and only the groups a chapter is in are encoded again, up to the chapter and from it on: a second
//! or two for each, in two passes and of the size they had, so they look as they did. Their pictures take the places of the same ones of the long encode.
//!
//! M6.1250: MPEG-2 encoded in one pass of a variable rate had used a player's buffer where the scene was hard, above the
//! clip's peak; its groups encoded again take as much as the buffer has room for ([`room_share`]), and their second pass
//! shares the bits between the picture types as the long encode did ([`sizes_of`]). M6.1260: in two passes, as much as
//! the buffer has room for too, with the long encode's reference pictures, each picture aimed at what it took there and
//! coded no finer ([`pictures_of`]).

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};

use disccraft_mpeg2venc::encoder::{PictureStats, slice_code};
use disccraft_project::Tick;
use disccraft_transcode::RateMode;
use disccraft_transcode::hd::{AccessUnit, HdCodec, HdOptions, HdPart};

use super::hd::{
    ClipCoding, HdSource, Stretch, black_part, cached_paths, encoded, frame_of_90k, frame_to_90k,
    join_hd_clips, trim_tick,
};
use super::{BdError, invalid};

/// The fewest pictures between two starts of an encoder where groups are encoded again around a join
/// ([`super::clip_joins`]): two IDR pictures next to each other must tell themselves apart (`idr_pic_id`), which two
/// encodes' do not.
pub(crate) const NEAREST: u64 = 2;
/// M6.1383: the fewest pictures between a chapter and the start of a group before it: one. A picture that is a group of its
/// own is numbered apart from the IDR pictures beside it ([`super::alone`]); before, a chapter one picture after the start
/// of a group started with it, a picture early.
const ON_CHAPTER: u64 = 1;
/// The steps (kbit/s) of the rate a group is encoded again at, and the least of them.
pub(crate) const RATE_STEP: u32 = 500;
/// The hundredths of the size the pictures had that they are encoded again in: less only when a player's buffer would not
/// hold them with the I picture there is more. M6.1201: a tenth more first, where the buffer is seen to hold it (a group
/// encoded again starts with an I picture where there was a P or B picture and has fewer pictures to share its bits;
/// in as many bits as before, its last pictures were coarse).
const SHARES: [u32; 4] = [110, 100, 85, 70];

/// The shares ([`SHARES`]) a group is tried at in turn: none over 100 when the long encode alone is not seen to fit a
/// player's buffer (then the first is taken without a look).
fn shares(alone: bool) -> impl Iterator<Item = u32> {
    SHARES
        .into_iter()
        .filter(move |share| alone || *share <= 100)
}

/// M6.1250: how many hundredths apart the shares are that a group of an MPEG-2 clip of variable rate is tried at, from the
/// one the buffer has room for ([`room_share`]) down to the least of [`SHARES`].
const ROOM_STEP: usize = 5;

/// M6.1250: the shares a group is tried at from `first` ([`room_share`]) down, [`ROOM_STEP`] apart.
fn room_shares(first: u32) -> impl Iterator<Item = u32> {
    let least = SHARES.last().copied().unwrap_or(first);
    (least..=first).rev().step_by(ROOM_STEP)
}

/// M6.1250: the share (hundredths) the groups of pictures `again` of a clip encoded with `options` (MPEG-2 of a variable rate),
/// which took `replaced` (its access units `again.units`), are encoded again in for a player's buffer to hold them and the
/// pictures behind them in time at the clip's peak (`units`: the clip's access units as they are so far): the room it has for
/// them over what they took with the I picture more ([`bits_of`]). At most the first of [`SHARES`] (a tenth more), and
/// above the peak where that leaves room. `None` when it is less than the least of them (they are tried as before then), or
/// not known.
///
/// A group took its pictures' bits at the clip's peak at most, so where the long encode had used the buffer to take more (a
/// hard scene: 31 to 33 Mbit/s of 30 over the group before a chapter) the group came out 3 to 10 % smaller, and the one
/// after it, with an I picture more than the pictures it takes the place of, far smaller still. Above the peak, though, a
/// player's buffer is short behind them unless the room is measured: the groups after them were encoded again smaller
/// ([`super::clip_joins`]).
fn room_share(
    units: &[AccessUnit],
    (replaced, again): (&[AccessUnit], &Again),
    rate: (u32, u32),
    options: &HdOptions,
) -> Option<u32> {
    let room = disccraft_transcode::hd::room_for(units, options, &again.units)?;
    let key = replaced.first().map_or(0, |unit| unit.len);
    let ends = again.starts.iter().skip(1).chain([&again.end]);
    let took: f64 = again
        .starts
        .iter()
        .zip(ends)
        .map(|(&start, &end)| bits_of((start, end), replaced, rate, key))
        .sum();
    let first = SHARES.first().copied()?;
    let least = SHARES.last().copied()?;
    // `as` saturates.
    let share = (room as f64 / took * 100.0).floor() as u32;
    (took > 0.0 && share >= least).then_some(share.min(first))
}

/// M6.1250: the bytes an I, a P and a B picture of `units` (groups of pictures, in decoding order) took on average; 0 for a
/// type they do not have. A B picture is one shown before a picture decoded earlier. `None` without an I picture.
fn sizes_of(units: &[AccessUnit]) -> Option<[u32; 3]> {
    let mut sums = [(0_u64, 0_u64); 3];
    let mut shown = i64::MIN;
    for unit in units {
        let kind = if unit.keyframe {
            0
        } else if unit.pts < shown {
            2
        } else {
            1
        };
        shown = shown.max(unit.pts);
        if let Some((sum, count)) = sums.get_mut(kind) {
            *sum = sum.saturating_add(u64::from(unit.len));
            *count = count.saturating_add(1);
        }
    }
    if sums.first().is_none_or(|(_, count)| *count == 0) {
        return None;
    }
    Some(
        sums.map(|(sum, count)| {
            u32::try_from(sum.checked_div(count).unwrap_or(0)).unwrap_or(u32::MAX)
        }),
    )
}

/// M6.1260: how many bytes of a picture of a clip's MPEG-2 stream are read for its first slice ([`slice_code`]): its
/// headers come first (a few hundred bytes with an I picture's sequence header).
const HEAD: u32 = 1 << 16;

/// M6.1260: the pictures `again` of a clip of MPEG-2 `units` (`rate`: its frames a second) in the stream `source` (one
/// DiscCraft encoded) in display order: what each took, the quantiser_scale_code its first slice starts with, and its type
/// (a B picture is one shown before a picture decoded earlier). `None` when that is not all known.
fn pictures_of(
    source: &HdSource,
    units: &[AccessUnit],
    rate: (u32, u32),
    again: &Again,
) -> Option<Vec<PictureStats>> {
    let HdSource::Encoded(es) = source else {
        return None;
    };
    let first = *again.starts.first()?;
    let count = usize::try_from(again.end.checked_sub(first)?).ok()?;
    let units = units.get(again.units.clone())?;
    if units.len() != count {
        return None;
    }
    let mut file = std::fs::File::open(es).ok()?;
    let mut pictures: Vec<Option<PictureStats>> = vec![None; count];
    let mut shown = i64::MIN;
    for unit in units {
        let head =
            disccraft_transcode::hd::read_unit(&mut file, unit.offset, unit.len.min(HEAD)).ok()?;
        let code = slice_code(&head)?;
        let place = frame_of_90k(unit.pts, rate)
            .and_then(|frame| u64::try_from(frame).ok())
            .and_then(|frame| frame.checked_sub(first))
            .and_then(|place| usize::try_from(place).ok())?;
        let picture = PictureStats {
            bits: u64::from(unit.len).saturating_mul(8),
            code,
            intra: unit.keyframe,
            bidirectional: !unit.keyframe && unit.pts < shown,
        };
        shown = shown.max(unit.pts);
        *pictures.get_mut(place)? = Some(picture);
    }
    pictures.into_iter().collect()
}

/// M6.1260: the pictures `pictures` (display order, those of [`pictures_of`] from `start` on) a group from `start` to
/// `end` is to look like: the first is an I picture as the one the long encode's group starts with, `key` (the
/// first of `pictures`), when it is not one; the last a P picture ([`last_as_p`]) where it and the one before it were B
/// pictures.
fn group_like(
    pictures: &[PictureStats],
    (start, end): (usize, usize),
) -> Option<Vec<PictureStats>> {
    let key = *pictures.first().filter(|picture| picture.intra)?;
    let mut group = pictures.get(start..end)?.to_vec();
    let first = group.first_mut()?;
    if !first.intra {
        *first = key;
    }
    if let Some(p) = last_as_p(&group)
        && let Some(last) = group.last_mut()
    {
        *last = p;
    }
    Some(group)
}

/// M6.1260: what the last of a group of the long encode's pictures (display order) is to look like when it and the one
/// before it were B pictures: the last P picture in front of them. A group before a chapter has no picture after it for a
/// B picture to be shown before, so its last picture is coded as a P picture when it is encoded again, and the B picture
/// before it is made from it. Coded in a B picture's bits it was coarse, and so were the pictures in front of it that gave
/// it some of theirs: the 3 before the first chapter of pp720_2 (720p50, 2-pass VBR) −1.6, −4.4 and −0.7 VMAF. A last B
/// picture behind a P picture keeps its own: no picture is made from it (coded as a P picture in a B picture's bits it looks
/// as it did, and the bits a P picture takes would be the others'). `None` when the group does not end with two B pictures,
/// or has no P picture.
fn last_as_p(group: &[PictureStats]) -> Option<PictureStats> {
    let [.., before, last] = group else {
        return None;
    };
    if !(before.bidirectional && last.bidirectional) {
        return None;
    }
    group
        .iter()
        .rev()
        .find(|picture| !picture.intra && !picture.bidirectional)
        .copied()
}

/// A part of a title's video: where it is read from, and its access units, timed from 0.
pub(crate) type Part = (HdSource, Vec<AccessUnit>);

/// A part of a title, and where it comes from.
#[derive(Clone)]
pub(crate) struct Piece<'a> {
    pub(crate) part: Part,
    /// How its clip was encoded (`None`: the black of a gap, and what goes on the disc as it is).
    pub(crate) encode: Option<&'a Encode>,
    /// The number of its first picture in the clip.
    pub(crate) first: u64,
}

impl<'a> Piece<'a> {
    /// The parts a clip is made of, one after the other.
    fn of(parts: Vec<Part>, encode: Option<&'a Encode>) -> impl Iterator<Item = Self> {
        let mut next = 0_u64;
        parts.into_iter().map(move |part| {
            let first = next;
            // (Each of an encoded clip's units is a picture.)
            next = next.saturating_add(u64::try_from(part.1.len()).unwrap_or(u64::MAX));
            Self {
                part,
                encode,
                first,
            }
        })
    }
}

/// How a clip of a title was encoded: what it takes to encode some of its pictures again.
#[derive(Clone)]
pub(crate) struct Encode {
    /// The clip's file.
    pub(crate) source: PathBuf,
    /// The time in it of the clip's first picture.
    pub(crate) from: Tick,
    /// The encoder's options, at the clip's own rates.
    pub(crate) options: HdOptions,
    /// What the cache's name says of the clip's quality.
    pub(crate) coding: ClipCoding,
    /// What the progress says is being made.
    pub(crate) label: String,
}

/// The title the clips are of.
pub(crate) struct Title<'a> {
    /// Where its encodes are kept.
    pub(crate) cache_dir: &'a Path,
    /// The cache's name for its format.
    pub(crate) format: &'a str,
    /// Its frames a second (numerator, denominator), and whether it is interlaced.
    pub(crate) rate: ((u32, u32), bool),
    /// The encoder's options for its gaps.
    pub(crate) options: &'a HdOptions,
}

/// Pictures of a clip that are encoded again, from the start of one of its groups to the start of a later one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Again {
    /// The numbers of the pictures an encode starts with, the first one's first.
    starts: Vec<u64>,
    /// The picture after the last one.
    end: u64,
    /// Their access units among the clip's.
    units: Range<usize>,
}

/// The pictures of a clip of `units` that have to be encoded again (`rate`: the clip's frames a second) for a group to start
/// with each of its pictures `chapters` (in order), none longer than `longest` pictures and none shorter than a quarter of a
/// `second` of them, where the clip has room (so few share no bits with the I picture they start with). M6.1383: a chapter on
/// the clip's second picture, on its last one, or right after another chapter has a group too, the picture before it or
/// the chapter's own picture a group alone.
fn again(
    units: &[AccessUnit],
    rate: (u32, u32),
    chapters: &[u64],
    (longest, second): (u64, u64),
) -> Vec<Again> {
    let apart = (second / 4).max(ON_CHAPTER);
    let count = u64::try_from(units.len()).unwrap_or(u64::MAX);
    // The pictures a group starts with that nothing before them is shown after (a closed group): the clip can be cut there.
    let mut keys: Vec<u64> = Vec::new();
    let mut shown = -1_i64;
    for (at, unit) in units.iter().enumerate() {
        let Some(frame) = frame_of_90k(unit.pts, rate) else {
            return Vec::new();
        };
        if unit.keyframe && shown < frame && i64::try_from(at).is_ok_and(|at| at == frame) {
            keys.push(at as u64);
        }
        shown = shown.max(frame);
    }
    // (One with pictures missing is not for this: its units are not its pictures' numbers.)
    if i64::try_from(count).map(|count| count - 1) != Ok(shown) {
        return Vec::new();
    }
    let mut found: Vec<Again> = Vec::new();
    for &chapter in chapters {
        if keys.binary_search(&chapter).is_ok() || chapter.saturating_add(ON_CHAPTER) > count {
            continue;
        }
        let before = keys.partition_point(|key| key.saturating_add(apart) <= chapter);
        let Some(&first) = keys
            .get(before.saturating_sub(1))
            .filter(|key| key.saturating_add(ON_CHAPTER) <= chapter)
        else {
            continue;
        };
        let after = keys.partition_point(|key| *key < chapter.saturating_add(apart));
        let end = keys.get(after).copied().unwrap_or(count);
        match found.last_mut() {
            Some(last) if first < last.end => {
                if last
                    .starts
                    .last()
                    .is_some_and(|start| start.saturating_add(ON_CHAPTER) <= chapter)
                {
                    last.starts.push(chapter);
                    last.end = last.end.max(end);
                }
            }
            _ => found.push(Again {
                starts: vec![first, chapter],
                end,
                units: 0..0,
            }),
        }
    }
    for again in &mut found {
        // Two groups (one that starts right before the chapter, and the one before that) are cut in the middle instead of
        // a picture before the end.
        let mut starts = Vec::with_capacity(again.starts.len());
        let ends = again.starts.iter().skip(1).chain([&again.end]);
        for (&start, &end) in again.starts.iter().zip(ends) {
            let pictures = end.saturating_sub(start);
            let groups = pictures.div_ceil(longest.max(ON_CHAPTER)).max(1);
            starts.extend((0..groups).map(|group| start + pictures * group / groups));
        }
        again.starts = starts;
        // (Every unit is at its picture's number where a closed group starts.)
        let unit = |picture: Option<&u64>| {
            usize::try_from(picture.copied().unwrap_or_default()).unwrap_or(usize::MAX)
        };
        again.units = unit(again.starts.first())..unit(Some(&again.end));
    }
    found
}

/// The lengths a gap of `pictures` black ones is made in, for a group to start with each of `chapters` (in order) that has
/// room (M6.878). M6.1383: each of them inside it, a picture apart too.
fn black(pictures: u64, chapters: &[u64]) -> Vec<u64> {
    let mut lengths = Vec::new();
    let mut from = 0_u64;
    for &chapter in chapters {
        if chapter >= from.saturating_add(ON_CHAPTER)
            && chapter.saturating_add(ON_CHAPTER) <= pictures
        {
            lengths.push(chapter.saturating_sub(from));
            from = chapter;
        }
    }
    lengths.push(pictures.saturating_sub(from));
    lengths
}

/// The picture (of `rate` a second) nearest the time `time` (27 MHz) of a title.
fn picture_at(time: i64, rate: (u32, u32)) -> Option<u64> {
    let per = i128::from(rate.1) * 27_000_000;
    if per == 0 {
        return None;
    }
    u64::try_from((i128::from(time) * i128::from(rate.0) + per / 2).div_euclid(per)).ok()
}

/// The bits the pictures `start..end` of a clip of `units` took, with an I picture as large as `key` bytes in front (the
/// first of them is one, or takes the place of another picture).
fn bits_of((start, end): (u64, u64), units: &[AccessUnit], rate: (u32, u32), key: u32) -> f64 {
    let bytes = units
        .iter()
        .filter(|unit| {
            !unit.keyframe
                && frame_of_90k(unit.pts, rate)
                    .and_then(|frame| u64::try_from(frame).ok())
                    .is_some_and(|frame| (start.saturating_add(1)..end).contains(&frame))
        })
        .map(|unit| u64::from(unit.len))
        .sum::<u64>();
    bytes.saturating_add(u64::from(key)) as f64 * 8.0
}

/// The kilobits a second a group is encoded again at for the pictures `start..end` of a clip of `units` to look as they did:
/// what they took, with an I picture as large as `key` bytes in front (`share` hundredths of that, [`bits_of`]); no more than
/// `peak`.
fn kbps(
    (start, end): (u64, u64),
    units: &[AccessUnit],
    rate: (u32, u32),
    (key, share, peak): (u32, u32, u32),
) -> u32 {
    let bits = bits_of((start, end), units, rate, key) * f64::from(share) / 100.0;
    let pictures = end.saturating_sub(start).max(1) as f64;
    // `as` saturates.
    let kbps = (bits * f64::from(rate.0) / f64::from(rate.1.max(1)) / pictures / 1000.0) as u32;
    kbps.max(1)
        .checked_next_multiple_of(RATE_STEP)
        .unwrap_or(u32::MAX)
        .min(peak)
}

/// How a group of pictures is encoded again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Coding<'a> {
    /// In how many hundredths of the size its pictures had ([`kbps`]).
    share: u32,
    /// M6.1250: the bytes an I, a P and a B picture of the long encode took there ([`sizes_of`]): MPEG-2's second pass
    /// shares its bits between the types as those ([`HdPart::like`]).
    like: Option<[u32; 3]>,
    /// M6.1250: above the clip's peak, as far as its share says ([`room_share`]).
    over: bool,
    /// M6.1260: the long encode's pictures there, in display order ([`pictures_of`]): MPEG-2's two passes code them as
    /// those ([`HdPart::like_pictures`]).
    pictures: Option<&'a [PictureStats]>,
}

/// The encoder's options for the pictures `start..end` of a clip of `units` (`rate`: its frames a second) that was encoded
/// with `options`, to be encoded again with an I picture as large as `key` bytes in front: in two passes, in `share`
/// hundredths of the size they had ([`kbps`]), at the clip's peak at most (M6.1250: `over` it as far as that goes, the
/// stream still saying the peak). M6.1240: CBR's too, its rate the peak (the stream says the same rate and buffer as the
/// clip's). A CBR part had been encoded again with the clip's own options, so it took its length's bits whatever its
/// pictures had had: the one with the long encode's I picture fewer (that I picture had taken more than its length's), the
/// one after a chapter more, and where that left a player's buffer short, the group after it was encoded again smaller
/// ([`super::clip_joins`]). MPEG-2 at 25 Mbit/s, two chapters inside groups: pbi (1080i50) −6 VMAF before the chapters, up
/// to +7 after them; pp720 −2 to −8 on the 45 pictures after.
fn options_again(
    options: &HdOptions,
    ((start, end), units, rate): ((u64, u64), &[AccessUnit], (u32, u32)),
    (key, share, over): (u32, u32, bool),
) -> HdOptions {
    let peak = match options.mode {
        RateMode::Cbr => options.target_kbps,
        RateMode::Vbr | RateMode::Vbr2Pass => options.max_kbps,
    };
    let most = if over { u32::MAX } else { peak };
    HdOptions {
        target_kbps: kbps((start, end), units, rate, (key, share, most)),
        max_kbps: peak,
        mode: RateMode::Vbr2Pass,
        ..options.clone()
    }
}

/// The pictures `again` of the clip that was made by `encode`, encoded again as `coding` says: a part for each group. `None`
/// when they did not come out as they have to be.
fn made(
    (encode, units): (&Encode, &[AccessUnit]),
    (again, coding): (&Again, Coding<'_>),
    title: &Title<'_>,
    progress: &mut dyn FnMut(f32),
) -> Result<Option<Vec<Part>>, BdError> {
    let (rate, _) = title.rate;
    let replaced = units.get(again.units.clone()).unwrap_or_default();
    let key = replaced.first().map_or(0, |unit| unit.len);
    let first = again.starts.first().copied().unwrap_or_default();
    let place = |picture: u64| usize::try_from(picture.saturating_sub(first)).unwrap_or(usize::MAX);
    let mut parts = Vec::with_capacity(again.starts.len());
    let ends = again.starts.iter().skip(1).chain([&again.end]);
    for (number, (&start, &end)) in again.starts.iter().zip(ends).enumerate() {
        let options = options_again(
            &encode.options,
            ((start, end), replaced, rate),
            (key, coding.share, coding.over),
        );
        let pictures = coding
            .pictures
            .and_then(|pictures| group_like(pictures, (place(start), place(end))));
        let of = again.starts.len().max(1) as f32;
        let part = pictures_again(
            (encode, start..end),
            (&options, (coding.like, pictures)),
            title,
            &mut |fraction| {
                progress((number as f32 + fraction) / of);
            },
        )?;
        let Some(part) = part else { return Ok(None) };
        parts.push(part);
    }
    Ok(Some(parts))
}

/// The pictures `range` of the clip that was made by `encode`, encoded again with `options` (and kept in the cache; M6.1250:
/// MPEG-2's second pass shares its bits between the picture types as `like` says, [`HdPart::like`]; M6.1260: or codes them
/// as `like_pictures`, [`HdPart::like_pictures`]). `None` when they did not come out as they have to be.
pub(crate) fn pictures_again(
    (encode, range): (&Encode, Range<u64>),
    (options, (like, like_pictures)): (&HdOptions, (Option<[u32; 3]>, Option<Vec<PictureStats>>)),
    title: &Title<'_>,
    progress: &mut dyn FnMut(f32),
) -> Result<Option<Part>, BdError> {
    let out_of_range = || invalid("trim point out of range");
    let (quality, rendering, _, preset) = encode.coding;
    let start = u32::try_from(range.start).map_err(|_| out_of_range())?;
    let from = trim_tick(start, title.rate.0)?;
    let pictures = disccraft_dvd::Encoded {
        from: Tick(encode.from.0.checked_add(from.0).ok_or_else(out_of_range)?),
        frames: u32::try_from(range.end.saturating_sub(range.start)).map_err(|_| out_of_range())?,
        held: false,
    };
    let (es, index, scan) = cached_paths(
        title.cache_dir,
        &encode.source,
        (
            (title.format, title.rate),
            (options.target_kbps, options.max_kbps),
            (quality, rendering, options.mode, preset),
        ),
        Stretch::Pictures(pictures, like, like_pictures.as_deref().map(fingerprint)),
    )?;
    let units = encoded(
        &encode.source,
        (&es, &index, scan.as_deref()),
        (
            options,
            &HdPart {
                range: (pictures.from, None),
                pictures: Some(u64::from(pictures.frames)),
                between: true,
                like,
                like_pictures,
            },
        ),
        progress,
    )?;
    // (A scene that starts with its last picture gives two IDR pictures in a row.)
    let twice = options.codec == HdCodec::H264
        && units.len() > 1
        && units.last().is_some_and(|unit| unit.keyframe);
    let whole = units.len() == pictures.frames as usize && !twice;
    Ok(whole.then_some((HdSource::Encoded(es), units)))
}

/// M6.1260: what tells pictures coded as `pictures` from those coded as others in the cache's key.
fn fingerprint(pictures: &[PictureStats]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pictures.hash(&mut hasher);
    hasher.finish()
}

/// The access units `range` of `units`, one a picture, timed from 0.
pub(crate) fn from_to(
    units: &[AccessUnit],
    range: Range<usize>,
    rate: (u32, u32),
) -> Result<Vec<AccessUnit>, BdError> {
    let first = i64::try_from(range.start).unwrap_or(i64::MAX);
    let moved = |time: i64| {
        frame_of_90k(time, rate)
            .and_then(|frame| frame.checked_sub(first))
            .and_then(|frame| frame_to_90k(frame, rate))
            .ok_or_else(|| invalid("HD time stamp out of range"))
    };
    let units = units.get(range).unwrap_or_default();
    units
        .iter()
        .map(|unit| {
            Ok(AccessUnit {
                pts: moved(unit.pts)?,
                dts: moved(unit.dts)?,
                ..unit.clone()
            })
        })
        .collect()
}

/// The clip `part` with the pictures of each of `again` from the parts beside them.
fn with_those(
    (source, units): &Part,
    again: &[(Again, Vec<Part>)],
    rate: (u32, u32),
) -> Result<Vec<Part>, BdError> {
    let mut parts = Vec::new();
    let own = |parts: &mut Vec<Part>, range: Range<usize>| -> Result<(), BdError> {
        let units = from_to(units, range, rate)?;
        if !units.is_empty() {
            parts.push((source.clone(), units));
        }
        Ok(())
    };
    let mut at = 0;
    for (again, made) in again {
        own(&mut parts, at..again.units.start)?;
        parts.extend(made.iter().cloned());
        at = again.units.end;
    }
    own(&mut parts, at..units.len())?;
    Ok(parts)
}

/// The parts of a title (`starts`: the picture each starts with) with a group of pictures on each of its chapters (`chapters`:
/// 27 MHz from the title's start), in those of them that were encoded (`encodes`, by their number; `None`: the
/// black of a gap). A chapter stays where
/// it was, up to a second behind the start of its group, when a player's buffer would not hold the pictures otherwise.
/// M6.1620: the black is made here, of the pictures `blacks` gives it (by its number), once. M6.1650: its files (each
/// stream and its index) go in `black_files`.
pub(crate) fn on_chapters<'a>(
    parts: Vec<Part>,
    (encodes, starts, blacks): (
        &'a BTreeMap<usize, Option<Encode>>,
        &[u64],
        &BTreeMap<usize, u64>,
    ),
    chapters: &[i64],
    title: &Title<'_>,
    (progress, black_files): (&mut dyn FnMut(&str, f32), &mut Vec<PathBuf>),
) -> Result<Vec<Piece<'a>>, BdError> {
    let (rate, _) = title.rate;
    let mut chapters: Vec<u64> = chapters
        .iter()
        .filter_map(|time| picture_at(*time, rate))
        .collect();
    chapters.sort_unstable();
    chapters.dedup();
    // A group is a second long at most (MPEG-2's a little shorter).
    let second = rate.0.div_ceil(rate.1.max(1));
    let mut pieces = Vec::with_capacity(parts.len());
    for (number, part) in parts.into_iter().enumerate() {
        let Some(encoded) = encodes.get(&number) else {
            pieces.extend(Piece::of(vec![part], None));
            continue;
        };
        let start = starts.get(number).copied().unwrap_or_default();
        let end = number
            .checked_add(1)
            .and_then(|next| starts.get(next))
            .copied()
            .unwrap_or(u64::MAX);
        let inside: Vec<u64> = chapters
            .iter()
            .filter(|chapter| (start..end).contains(chapter))
            .map(|chapter| chapter.saturating_sub(start))
            .collect();
        let Some(encode) = encoded else {
            let pictures = blacks
                .get(&number)
                .copied()
                .unwrap_or_else(|| u64::try_from(part.1.len()).unwrap_or(u64::MAX));
            for pictures in black(pictures, &inside) {
                let part = black_part(title.cache_dir, pictures, title.format, title.options)?;
                if let HdSource::Encoded(es) = &part.0 {
                    black_files.extend([es.clone(), es.with_extension("idx")]);
                }
                pieces.extend(Piece::of(vec![part], None));
            }
            continue;
        };
        let mpeg2 = encode.options.codec == HdCodec::Mpeg2;
        // M6.1328: the encode's own (an asset's own N).
        let longest = disccraft_transcode::hd::longest_gop(&encode.options);
        let found = again(
            &part.1,
            rate,
            &inside,
            (u64::from(longest), u64::from(second)),
        );
        // (What a player's buffer does not hold of the long encode alone is not for this to tell.)
        let held = |parts: &[Part]| -> Result<bool, BdError> {
            let (_, units) = join_hd_clips(parts.to_vec(), rate)?;
            Ok(disccraft_dvd::fits_a_buffer(&units, mpeg2))
        };
        // M6.1250: MPEG-2 in one pass of a variable rate is looked at at the clip's peak, as the title is
        // ([`super::clip_joins`]). M6.1260: in two passes too.
        let variable = mpeg2 && encode.options.mode == RateMode::Vbr;
        let two_passes = mpeg2 && encode.options.mode == RateMode::Vbr2Pass;
        let in_time = |parts: &[Part]| -> Result<bool, BdError> {
            let (_, units) = join_hd_clips(parts.to_vec(), rate)?;
            Ok(disccraft_transcode::hd::late_groups(&units, &encode.options, 0).is_none())
        };
        let alone = found.is_empty() || held(std::slice::from_ref(&part))?;
        let roomy =
            (variable || two_passes) && !found.is_empty() && in_time(std::slice::from_ref(&part))?;
        let of = found.len().max(1) as f32;
        let mut groups: Vec<(Again, Vec<Part>)> = Vec::with_capacity(found.len());
        for (done, again) in found.into_iter().enumerate() {
            let replaced = part.1.get(again.units.clone()).unwrap_or_default();
            let like = if variable { sizes_of(replaced) } else { None };
            let pictures = if two_passes {
                pictures_of(&part.0, &part.1, rate, &again)
            } else {
                None
            };
            // (Above the peak only like the long encode's types or pictures: the encoder takes such a target only then.)
            let first = if roomy && (like.is_some() || pictures.is_some()) {
                let (_, units) = join_hd_clips(with_those(&part, &groups, rate)?, rate)?;
                room_share(&units, (replaced, &again), rate, &encode.options)
            } else {
                None
            };
            // M6.1250: from the share the buffer has room for down, each looked at at the clip's peak; then as before.
            let over = first.into_iter().flat_map(room_shares).map(|share| Coding {
                share,
                like,
                over: true,
                pictures: pictures.as_deref(),
            });
            let before = shares(alone).map(|share| Coding {
                share,
                like,
                over: false,
                pictures: pictures.as_deref(),
            });
            for coding in over.chain(before) {
                let made = made(
                    (encode, &part.1),
                    (&again, coding),
                    title,
                    &mut |fraction| {
                        progress(&encode.label, (done as f32 + fraction) / of);
                    },
                )?;
                let Some(made) = made else { break };
                groups.push((again.clone(), made));
                let with = with_those(&part, &groups, rate)?;
                let kept = if coding.over {
                    in_time(&with)?
                } else {
                    !alone || held(&with)?
                };
                if kept {
                    break;
                }
                let _ = groups.pop();
            }
        }
        let made = if groups.is_empty() {
            vec![part]
        } else {
            with_those(&part, &groups, rate)?
        };
        pieces.extend(Piece::of(made, Some(encode)));
    }
    Ok(pieces)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::unreachable)]

    use disccraft_mpeg2venc::encoder::PictureStats;
    use disccraft_transcode::RateMode;
    use disccraft_transcode::hd::{AccessUnit, HdCodec, HdOptions};

    use super::{
        Again, Encode, Title, again, black, group_like, kbps, last_as_p, options_again, picture_at,
        pictures_again, pictures_of, room_share, room_shares, shares, sizes_of, with_those,
    };
    use crate::hd::HdSource;

    const RATE: (u32, u32) = (24_000, 1001);

    fn time(frame: i64) -> i64 {
        crate::hd::frame_to_90k(frame, RATE).unwrap()
    }

    /// A clip of as many pictures, in groups of 24 and each with a B picture behind every P picture.
    fn clip(pictures: i64) -> Vec<AccessUnit> {
        let mut units = Vec::new();
        for first in (0..pictures).step_by(24) {
            let end = (first + 24).min(pictures);
            let mut shown = vec![first];
            let mut at = first + 1;
            while at < end {
                let anchor = (at + 1).min(end - 1);
                shown.push(anchor);
                if anchor > at {
                    shown.push(at);
                }
                at = anchor + 1;
            }
            for frame in shown {
                let number = units.len() as i64;
                units.push(AccessUnit {
                    offset: number as u64 * 100,
                    len: if frame == first { 50_000 } else { 10_000 },
                    pts: time(frame),
                    dts: time(number - 1),
                    keyframe: frame == first,
                });
            }
        }
        units
    }

    /// Where the groups of a clip of as many pictures are cut for its chapters.
    fn cuts(pictures: i64, chapters: &[u64]) -> Vec<(Vec<u64>, u64)> {
        again(&clip(pictures), RATE, chapters, (24, 24))
            .into_iter()
            .map(|again| {
                assert_eq!(again.units, again.starts[0] as usize..again.end as usize);
                (again.starts, again.end)
            })
            .collect()
    }

    /// M6.1260: the long encode's pictures of the groups encoded again, in display order, as its stream tells of them: what
    /// each took, the quantiser_scale_code of its first slice and its type; none from a stream DiscCraft did not encode, or
    /// with a picture without a slice. A group from a chapter on is to look like them with the long encode's I picture first.
    #[test]
    fn the_pictures_encoded_again_are_to_look_as_the_long_encode_had_them() {
        let dir = disccraft_test_support::TempDir::new("chapter-pictures").unwrap();
        let es = dir.path().join("clip.m2v");
        let mut data = Vec::new();
        let mut units = clip(48);
        let code = |frame: i64| 5 + (frame % 7) as u8;
        for unit in &mut units {
            let frame = crate::hd::frame_of_90k(unit.pts, RATE).unwrap();
            unit.offset = data.len() as u64;
            // A picture header, then a slice.
            data.extend([0, 0, 1, 0, 0x12, 0x34, 0, 0, 1, 0xB5, 0x8F]);
            data.extend([0, 0, 1, 1, code(frame) << 3, 0x55, 0xAA]);
            unit.len = (data.len() as u64 - unit.offset) as u32 + (frame as u32) * 3;
            data.extend(std::iter::repeat_n(0x77, frame as usize * 3));
        }
        std::fs::write(&es, &data).unwrap();
        let found = again(&units, RATE, &[30], (24, 24));
        assert_eq!(found.len(), 1);
        let source = HdSource::Encoded(es.clone());
        let pictures = pictures_of(&source, &units, RATE, &found[0]).unwrap();
        assert_eq!(pictures.len(), 24);
        for (place, picture) in pictures.iter().enumerate() {
            let frame = 24 + place as i64;
            assert_eq!(picture.code, code(frame), "{frame}");
            assert_eq!(picture.bits, (18 + frame as u64 * 3) * 8, "{frame}");
            assert_eq!(picture.intra, frame == 24, "{frame}");
            // (A B picture behind every P picture: the odd ones but the last.)
            assert_eq!(
                picture.bidirectional,
                frame % 2 == 1 && frame != 47,
                "{frame}"
            );
        }
        assert!(pictures_of(&HdSource::File(es.clone()), &units, RATE, &found[0]).is_none());
        let mut cut = units.clone();
        cut[30].len = 8;
        assert!(pictures_of(&source, &cut, RATE, &found[0]).is_none());

        let group = group_like(&pictures, (6, 24)).unwrap();
        assert_eq!(group.len(), 18);
        assert_eq!(group[0], pictures[0]);
        assert_eq!(&group[1..], &pictures[7..]);
        assert_eq!(group_like(&pictures, (0, 6)).unwrap(), &pictures[..6]);
        assert!(group_like(&pictures[1..], (0, 6)).is_none());
        assert!(group_like(&pictures, (6, 30)).is_none());
    }

    /// M6.1260: a group that ends with two B pictures of the long encode (before a chapter) ends with a P picture when it is
    /// encoded again, the B picture before it made from it: it is to look like the P picture in front of them. One B picture
    /// behind a P picture keeps its own.
    #[test]
    fn a_group_that_ends_with_two_b_pictures_ends_with_a_p_picture() {
        let picture = |bits: u64, code: u8, kind: u8| PictureStats {
            bits,
            code,
            intra: kind == 0,
            bidirectional: kind == 2,
        };
        // I B B P B B P B B, then a P and a B.
        let pictures = [
            picture(640_000, 4, 0),
            picture(80_000, 9, 2),
            picture(88_000, 9, 2),
            picture(320_000, 6, 1),
            picture(96_000, 9, 2),
            picture(104_000, 9, 2),
            picture(352_000, 6, 1),
            picture(112_000, 9, 2),
            picture(120_000, 9, 2),
            picture(360_000, 6, 1),
            picture(128_000, 9, 2),
        ];
        assert_eq!(last_as_p(&pictures[..9]), Some(pictures[6]));
        assert_eq!(last_as_p(&pictures[..7]), None);
        assert_eq!(last_as_p(&pictures), None);
        assert_eq!(last_as_p(&pictures[8..9]), None);
        // (No P picture in front.)
        assert_eq!(last_as_p(&pictures[..3]), None);
        assert_eq!(
            group_like(&pictures, (4, 9)).unwrap(),
            [
                pictures[0],
                pictures[5],
                pictures[6],
                pictures[7],
                pictures[6]
            ]
        );
        assert_eq!(
            group_like(&pictures, (4, 11)).unwrap()[1..],
            pictures[5..11]
        );
    }

    #[test]
    fn only_the_groups_with_a_chapter_are_encoded_again() {
        // On a group's start there is one already. (Picture 100 is too near to the start of its own.)
        assert!(cuts(240, &[0, 24, 72]).is_empty());
        assert_eq!(cuts(240, &[30]), [(vec![24, 30], 48)]);
        assert_eq!(
            cuts(240, &[30, 100, 110, 200]),
            [
                (vec![24, 30], 48),
                (vec![72, 86, 100, 110], 120),
                (vec![192, 200], 216)
            ]
        );
        // The last group ends with the clip.
        assert_eq!(cuts(230, &[228]), [(vec![216, 228], 230)]);
        // M6.1383: the clip's second picture (the first one alone), and its last one (alone).
        assert_eq!(
            cuts(230, &[1, 229]),
            [(vec![0, 1], 24), (vec![216, 229], 230)]
        );
    }

    /// A chapter beside the start of a group: none longer than a second, and none of one picture but where a chapter has
    /// no other room (M6.1383).
    #[test]
    fn a_chapter_beside_a_group_is_cut_with_the_next_one() {
        assert_eq!(cuts(240, &[25]), [(vec![0, 12, 25], 48)]);
        assert_eq!(cuts(240, &[23]), [(vec![0, 23, 35], 48)]);
        // M6.1383: two a picture apart: the first one alone.
        assert_eq!(cuts(240, &[30, 31]), [(vec![24, 30, 31], 48)]);
        // Four pictures before the next group: up to the one after that, in two halves.
        assert_eq!(cuts(240, &[44]), [(vec![24, 44, 58], 72)]);
        // Two in groups that meet.
        assert_eq!(cuts(240, &[47, 50]), [(vec![24, 47, 50], 72)]);
    }

    /// An open group (pictures before its I picture that are decoded after it) is no place to cut a clip at, and neither is
    /// any in a clip with a picture missing.
    #[test]
    fn clips_are_cut_at_closed_groups_only() {
        let mut units = clip(72);
        // The last picture of the first group is decoded after the second one's I picture.
        let (a, b) = (units[23].pts, units[24].pts);
        assert!(a < b);
        units.swap(23, 24);
        let found = again(&units, RATE, &[30], (24, 24));
        assert_eq!(found[0].starts.first(), Some(&0));
        assert_eq!(found[0].end, 48);
        let mut units = clip(72);
        let _ = units.remove(40);
        assert!(again(&units, RATE, &[30], (24, 24)).is_empty());
        assert!(again(&[], RATE, &[30], (24, 24)).is_empty());
    }

    /// M6.878: the black between two clips is cut at its chapters. M6.1383: one a picture from another, or from the gap's
    /// start or end, too.
    #[test]
    fn a_gap_is_cut_at_its_chapters() {
        assert_eq!(black(50, &[]), [50]);
        assert_eq!(black(50, &[0]), [50]);
        assert_eq!(black(50, &[1, 20, 21, 30, 49]), [1, 19, 1, 9, 19, 1]);
        assert_eq!(black(50, &[50]), [50]);
    }

    #[test]
    fn a_chapter_is_on_the_picture_nearest_to_it() {
        // Frame 101 of 29.97 a second is picture 80.8 of 23.976.
        let time = 101 * 1001 * 27_000_000 / 30_000;
        assert_eq!(picture_at(time, RATE), Some(81));
        assert_eq!(picture_at(0, RATE), Some(0));
        assert_eq!(picture_at(-27_000_000, RATE), None);
        assert_eq!(picture_at(27_000_000, (25, 0)), None);
    }

    /// The rate is what the pictures took, the first of them as an I picture.
    #[test]
    fn the_rate_is_the_one_the_pictures_had() {
        let units = clip(72);
        // 50 000 + 17 x 10 000 bytes in 0.75 s: 2 344 kbit/s.
        let peak = |peak| kbps((30, 48), &units, RATE, (50_000, 100, peak));
        assert_eq!(peak(38_000), 2_500);
        assert_eq!(peak(2_000), 2_000);
        assert_eq!(kbps((30, 48), &units, RATE, (50_000, 85, 38_000)), 2_000);
        // The I picture there was (48) is not among them: 50 000 + 18 x 10 000 bytes in 0.83 s.
        assert_eq!(kbps((40, 60), &units, RATE, (50_000, 100, 38_000)), 2_500);
        assert_eq!(kbps((0, 2), &[], RATE, (0, 100, 38_000)), 500);
    }

    /// M6.1201: a group is tried with a tenth more first, and only where a player's buffer is looked at.
    #[test]
    fn a_group_is_tried_with_a_tenth_more_first() {
        assert_eq!(shares(true).collect::<Vec<_>>(), [110, 100, 85, 70]);
        assert_eq!(shares(false).collect::<Vec<_>>(), [100, 85, 70]);
        // 2 344 kbit/s and a tenth: 2 578.
        assert_eq!(
            kbps((30, 48), &clip(72), RATE, (50_000, 110, 38_000)),
            3_000
        );
    }

    /// M6.1240: CBR is encoded again as VBR is, in two passes and in the size its pictures had, at its rate at most (it was
    /// encoded again at its own rate, whatever the pictures had).
    #[test]
    fn cbr_is_encoded_again_in_the_size_its_pictures_had() {
        let units = clip(72);
        let cbr = HdOptions {
            width: 1920,
            height: 1080,
            fps_num: RATE.0,
            fps_den: RATE.1,
            target_kbps: 25_000,
            max_kbps: 30_000,
            codec: HdCodec::Mpeg2,
            quality: 5,
            rendering: disccraft_transcode::Rendering::default(),
            mode: RateMode::Cbr,
            interlaced: false,
            wide: true,
            preset: Default::default(),
        };
        let again = |options: &HdOptions, share| {
            options_again(options, ((30, 48), &units, RATE), (50_000, share, false))
        };
        // 2 344 kbit/s (as `the_rate_is_the_one_the_pictures_had`), and a tenth more: 2 578.
        for codec in [HdCodec::Mpeg2, HdCodec::H264] {
            let cbr = HdOptions {
                codec,
                ..cbr.clone()
            };
            let made = again(&cbr, 110);
            assert_eq!(made.mode, RateMode::Vbr2Pass, "{codec:?}");
            assert_eq!(
                (made.target_kbps, made.max_kbps, made.codec),
                (3_000, 25_000, codec)
            );
        }
        let slow = HdOptions {
            target_kbps: 2_000,
            ..cbr.clone()
        };
        let made = again(&slow, 110);
        assert_eq!((made.target_kbps, made.max_kbps), (2_000, 2_000));
        let vbr = HdOptions {
            mode: RateMode::Vbr,
            ..cbr.clone()
        };
        let made = again(&vbr, 100);
        assert_eq!(made.mode, RateMode::Vbr2Pass);
        assert_eq!((made.target_kbps, made.max_kbps), (2_500, 30_000));
    }

    /// MPEG-2 at 30 Mbit/s at most, as the four clips of M6.1250 were.
    fn vbr(max_kbps: u32) -> HdOptions {
        HdOptions {
            width: 1920,
            height: 1080,
            fps_num: RATE.0,
            fps_den: RATE.1,
            target_kbps: max_kbps.min(25_000),
            max_kbps,
            codec: HdCodec::Mpeg2,
            quality: 5,
            rendering: disccraft_transcode::Rendering::default(),
            mode: RateMode::Vbr,
            interlaced: false,
            wide: true,
            preset: Default::default(),
        }
    }

    /// M6.1250: a group of one-pass VBR may be encoded again above the clip's peak, its stream still saying the peak.
    #[test]
    fn a_group_may_be_encoded_again_above_the_peak() {
        let units = clip(72);
        let slow = vbr(2_000);
        let again = |over| options_again(&slow, ((30, 48), &units, RATE), (50_000, 110, over));
        // 2 344 kbit/s and a tenth: 2 578.
        let made = again(true);
        assert_eq!(made.mode, RateMode::Vbr2Pass);
        assert_eq!((made.target_kbps, made.max_kbps), (3_000, 2_000));
        let made = again(false);
        assert_eq!((made.target_kbps, made.max_kbps), (2_000, 2_000));
    }

    /// M6.1250: the bytes an I, a P and a B picture took on average; a B picture is one shown before one decoded earlier.
    #[test]
    fn the_sizes_of_the_picture_types_are_their_means() {
        let unit = |pts: i64, len: u32| AccessUnit {
            offset: 0,
            len,
            pts: time(pts),
            dts: 0,
            keyframe: pts == 0,
        };
        // I0 P3 B1 B2 P6 B4 B5.
        let units = [
            unit(0, 60_000),
            unit(3, 20_000),
            unit(1, 5_000),
            unit(2, 7_000),
            unit(6, 30_000),
            unit(4, 9_000),
            unit(5, 3_000),
        ];
        assert_eq!(sizes_of(&units), Some([60_000, 25_000, 6_000]));
        assert_eq!(sizes_of(&units[..2]), Some([60_000, 20_000, 0]));
        assert_eq!(sizes_of(&units[1..]), None);
        assert_eq!(sizes_of(&[]), None);
        // The test clip: an I picture and 23 others of 10 000 bytes.
        assert_eq!(sizes_of(&clip(24)), Some([50_000, 10_000, 10_000]));
    }

    /// M6.1250: the shares a group is tried at from the one the buffer has room for, five hundredths apart.
    #[test]
    fn the_shares_go_down_from_the_room() {
        let all = |first| room_shares(first).collect::<Vec<_>>();
        assert_eq!(all(102), [102, 97, 92, 87, 82, 77, 72]);
        assert_eq!(all(110), [110, 105, 100, 95, 90, 85, 80, 75, 70]);
        assert_eq!(all(70), [70]);
        assert!(all(60).is_empty());
    }

    /// M6.1250: the share is what a player's buffer has room for over the size the pictures had, a tenth more at most;
    /// `None` below the least of the shares.
    #[test]
    fn the_share_is_the_room_the_buffer_has() {
        let found = again(&clip(72), RATE, &[30], (24, 24));
        let [group] = found.as_slice() else {
            unreachable!()
        };
        let share = |units: &[AccessUnit], options: &HdOptions| {
            let replaced = &units[group.units.clone()];
            room_share(units, (replaced, group), RATE, options)
        };
        // A light clip at 30 Mbit/s: the buffer stays full.
        assert_eq!(share(&clip(72), &vbr(30_000)), Some(110));
        // At 2 Mbit/s, with the I picture after them almost as large as the buffer, there is room for about nine tenths of
        // the 2 560 000 bits they took; with a larger one, for less than the least share.
        let heavy = |len| {
            let mut units = clip(72);
            units[48].len = len;
            units
        };
        let some = share(&heavy(1_092_000), &vbr(2_000));
        assert!(
            some.is_some_and(|share| (80..=100).contains(&share)),
            "{some:?}"
        );
        assert_eq!(share(&heavy(1_300_000), &vbr(2_000)), None);
        // Nothing is known of HEVC's buffer.
        let hevc = HdOptions {
            codec: HdCodec::Hevc,
            ..vbr(30_000)
        };
        assert_eq!(share(&clip(72), &hevc), None);
    }

    #[test]
    fn the_new_groups_take_the_places_of_the_old_ones() {
        let own = (HdSource::File("own".into()), clip(96));
        let part = |name: &str, pictures| (HdSource::File(name.into()), clip(pictures));
        let group = |starts: Vec<u64>, end: u64| Again {
            units: starts[0] as usize..end as usize,
            starts,
            end,
        };
        let groups = [
            (group(vec![0, 10], 24), vec![part("a", 10), part("b", 14)]),
            (group(vec![48, 60], 72), vec![part("c", 12), part("d", 12)]),
        ];
        let parts = with_those(&own, &groups, RATE).unwrap();
        let names: Vec<(String, usize)> = parts
            .iter()
            .map(|(source, units)| match source {
                HdSource::File(path) => (path.display().to_string(), units.len()),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            names,
            [
                ("a", 10),
                ("b", 14),
                ("own", 24),
                ("c", 12),
                ("d", 12),
                ("own", 24)
            ]
            .map(|(name, units)| (name.to_owned(), units))
        );
        // Its own units are where they were in its file, and timed from the first of them.
        assert_eq!(parts[2].1[0].offset, 2_400);
        assert_eq!((parts[2].1[0].pts, parts[2].1[0].dts), (0, time(-1)));
        assert_eq!(parts[5].1[0].offset, 7_200);
        assert_eq!(parts[5].1[0].pts, 0);
        // One picture after the other, as before.
        let (_, units) = crate::hd::join_hd_clips(parts, RATE).unwrap();
        let mut shown: Vec<i64> = units.iter().map(|unit| unit.pts).collect();
        shown.sort_unstable();
        assert_eq!(shown, (0..96).map(time).collect::<Vec<_>>());
        assert!(units.array_windows().all(|[a, b]| a.dts < b.dts));
    }

    /// M6.1257: the pictures of a clip encoded again with the bits shared between the picture types as the long encode's
    /// groups had them (M6.1250) are other pictures for other groups, and the cache keeps them apart. A build that took a
    /// chapter's groups from a build before, where the same pictures at the same rate had been made like other groups (the
    /// clip's place, and so the groups made smaller where it is joined to the one before, had changed), was not as a fresh
    /// build makes it. M6.1260: and so are those coded as other pictures of the long encode (2-pass VBR). Needs ffmpeg to
    /// make the clip; skipped without.
    #[test]
    fn pictures_made_like_other_groups_are_kept_apart_in_the_cache() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("bd-like-groups").unwrap();
        let source = dir.join("clip.mp4");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=s=1280x720:r=24000/1001:d=1,format=yuv420p")
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-qp", "10"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        let options = HdOptions {
            width: 1280,
            height: 720,
            mode: RateMode::Vbr2Pass,
            target_kbps: 6_000,
            max_kbps: 12_000,
            ..vbr(12_000)
        };
        let encode = Encode {
            source,
            from: disccraft_project::Tick(0),
            options: options.clone(),
            coding: (
                5,
                disccraft_transcode::Rendering::default(),
                RateMode::Vbr,
                Default::default(),
            ),
            label: String::new(),
        };
        let encoded = |cache: &str, like: (Option<[u32; 3]>, Option<Vec<PictureStats>>)| {
            let cache = dir.join(cache);
            let title = Title {
                cache_dir: &cache,
                format: "720p23.976",
                rate: (RATE, false),
                options: &options,
            };
            let made = pictures_again((&encode, 0..12), (&options, like), &title, &mut |_| {});
            let (_, units) = made.unwrap().unwrap();
            units.iter().map(|unit| unit.len).collect::<Vec<_>>()
        };
        // A large I picture and small B pictures, then the three alike.
        let first = encoded("cache", (Some([150_000, 30_000, 5_000]), None));
        let again = encoded("cache", (Some([40_000, 40_000, 40_000]), None));
        let fresh = encoded("fresh", (Some([40_000, 40_000, 40_000]), None));
        assert_ne!(first, fresh);
        assert_eq!(again, fresh);
        // M6.1260: I B B P B B P B B P B P, a large I picture and fine P pictures, then all coarse and alike.
        let pictures = |sizes: [u64; 3], codes: [u8; 3]| {
            (0..12)
                .map(|shown| {
                    let kind = match shown {
                        0 => 0,
                        3 | 6 | 9 | 11 => 1,
                        _ => 2,
                    };
                    PictureStats {
                        bits: sizes[kind] * 8,
                        code: codes[kind],
                        intra: kind == 0,
                        bidirectional: kind == 2,
                    }
                })
                .collect::<Vec<_>>()
        };
        let fine = pictures([150_000, 60_000, 20_000], [3, 5, 8]);
        let coarse = pictures([40_000, 40_000, 40_000], [12, 12, 12]);
        let first = encoded("pictures", (None, Some(fine)));
        let again = encoded("pictures", (None, Some(coarse.clone())));
        let fresh = encoded("fresh pictures", (None, Some(coarse)));
        assert_ne!(first, fresh);
        assert_eq!(again, fresh);
    }
}
