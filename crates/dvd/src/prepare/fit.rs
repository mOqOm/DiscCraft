//! M6.1616: a disc that came out larger than the one the project is for, made again at a lower bit rate so that it fits
//! (docs/backlog.md 3, M6.1569's plan). The estimate's rates are worked out of what it counts, and one that counted too
//! little made a disc the blank could not hold; the build said so at its end (M6.1569), and nothing could be done about it
//! but to lower a rate by hand. Now the end of such a build offers to take what it came out too large by, and a little
//! more, off what the titles DiscCraft converts at a rate of its own may have of the disc, and to build again.
//!
//! What is taken off is kept as an answer of the media cache ([`disccraft_transcode::remember_answer`], M6.1556: kept
//! between runs of the program in the cache's folder, forgotten by its Clean, and until the program ends without one), so
//! the project's file and its schema stay as they are. Its key is what the rates are worked out of ([`sd_about`],
//! [`hd_about`]): the disc's kind, its capacity and its video, the room the titles have, how long and how large what goes
//! on the disc is, and the size, the time and the name of each file converted at the shared rate. The estimate, the
//! project's check, the build, Transcode Now and the transcodes' cache keys (their rates) all work their rates out there
//! (`budget_with_probe`, `hd_on_sd_fit`, `hd_budget_with`), so each sees the same; a project changed so that its rates
//! are worked out of anything else (a clip taken off, another kind or size of disc, another file) has another key and
//! nothing taken off, and the same project again has its own again. The build and the estimate work the rates out of
//! copies of the project made as the disc is (`as_built`, [`crate::of_the_disc`]), which may count otherwise: the keys of
//! every copy a build and the estimate worked out are kept together ([`Watch`]), and so is each plan's mark, by which
//! [`forget_fit`] takes the lower rate back (the Build panel's Use the Usual Bit Rate).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use disccraft_project::{Project, Timeline};

use super::Scan;

/// The kind of the answers that say what is taken off (letters and digits).
const KIND: &str = "discFit";
/// The kind of the answers that say that a plan's lower rate is no longer wanted ([`forget_fit`]).
const FORGOTTEN: &str = "discFitForgotten";
/// What the keys are made of; another number for another way of making them.
const VERSION: u32 = 1;
/// The most estimates a plan is worked out with ([`disc_fit`]). M6.1622: from half a percent of the capacity, what is
/// taken off reaches the whole of it in eight doublings (rates at their most), and the rest bring it nearer.
const MOST_TRIES: usize = 16;

thread_local! {
    /// The bytes every budget on this thread takes off while a plan is tried ([`Trial`]).
    static TRIAL: Cell<Option<u64>> = const { Cell::new(None) };
    /// What the budgets worked out on this thread while [`Watch`]es are held, the latest last.
    static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

/// What the budgets worked out while a [`Watch`] was held.
#[derive(Default)]
struct Seen {
    /// Their keys.
    keys: BTreeSet<String>,
    /// What they took off, by the mark of the plan that took it.
    taken: BTreeMap<String, u64>,
}

/// M6.1616: while held, what the budgets worked out on this thread are kept: their keys and what they took off. One inside
/// another hands what it saw on to that one when it ends.
#[must_use]
pub struct Watch(());

impl Watch {
    /// Starts watching.
    pub fn new() -> Self {
        SEEN.with_borrow_mut(|seen| seen.push(Seen::default()));
        Self(())
    }

    /// The keys seen so far.
    fn keys() -> Vec<String> {
        SEEN.with_borrow(|seen| {
            (seen.last()).map_or_else(Vec::new, |seen| seen.keys.iter().cloned().collect())
        })
    }

    /// The most that was taken off while watching (0: nothing).
    #[must_use]
    pub fn taken_off() -> u64 {
        SEEN.with_borrow(|seen| {
            (seen.last())
                .and_then(|seen| seen.taken.values().max().copied())
                .unwrap_or(0)
        })
    }

    /// The marks of the plans whose lower rates were taken.
    fn marks() -> Vec<String> {
        SEEN.with_borrow(|seen| {
            (seen.last()).map_or_else(Vec::new, |seen| seen.taken.keys().cloned().collect())
        })
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        SEEN.with_borrow_mut(|seen| {
            if let Some(ended) = seen.pop()
                && let Some(outer) = seen.last_mut()
            {
                outer.keys.extend(ended.keys);
                outer.taken.extend(ended.taken);
            }
        });
    }
}

/// While held, every budget on this thread takes `bytes` off, whatever is remembered ([`disc_fit`] tries its plans so).
struct Trial(Option<u64>);

impl Trial {
    fn new(bytes: u64) -> Self {
        Self(TRIAL.replace(Some(bytes)))
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        TRIAL.set(self.0);
    }
}

/// What is taken off the room of the titles whose rates are worked out by the key `about`, on a disc of `capacity` bytes:
/// what a plan remembered for it ([`DiscFit::remember`]) and no one took back ([`forget_fit`]); 0 without one. It is read
/// as what may be damaged, or written by another program: one that is not a number less than the capacity is none.
pub(super) fn taken_off(about: String, capacity: u64) -> u64 {
    let trial = TRIAL.get();
    let found = match trial {
        Some(bytes) => Some((bytes, None)),
        None => remembered(&about),
    };
    let (bytes, mark) = found
        .filter(|(bytes, _)| *bytes < capacity)
        .unwrap_or((0, None));
    SEEN.with_borrow_mut(|seen| {
        if let Some(seen) = seen.last_mut() {
            if let Some(mark) = mark.filter(|_| bytes > 0) {
                let _ = seen.taken.insert(mark, bytes);
            }
            let _ = seen.keys.insert(about);
        }
    });
    bytes
}

/// What a plan remembered for the key `about`, and its mark; `None` without one, or with one taken back.
fn remembered(about: &str) -> Option<(u64, Option<String>)> {
    let text = disccraft_transcode::remembered_answer(KIND, about)?;
    let (bytes, mark) = text.split_once(' ')?;
    let bytes = bytes.parse::<u64>().ok()?;
    let forgotten = disccraft_transcode::remembered_answer(FORGOTTEN, mark).is_some();
    (!forgotten).then(|| (bytes, Some(mark.to_owned())))
}

/// What the keys of a project begin with: the way they are made, the disc's kind, its capacity and its video.
fn disc_about(project: &Project) -> String {
    let settings = &project.settings;
    format!(
        "{VERSION} {:?} {} {:?} {:?} {:?}",
        settings.kind,
        settings.capacity.bytes(),
        settings.standard,
        settings.bd_video,
        settings.bd_codec
    )
}

/// The key of the rates of a DVD's titles, or a Blu-ray's in SD MPEG-2 with its HD titles weighed in: the disc's, the bits
/// of the disc the titles have (`room`, nothing taken off) and the scan's numbers, with the files converted at the shared
/// rate ([`Scan::sources`]).
pub(super) fn sd_about(project: &Project, room: u64, scan: &Scan) -> String {
    format!(
        "sd {} {room} {:x} {} {:x} {} {} {:x} {:016x}",
        disc_about(project),
        scan.transcode_seconds.to_bits(),
        scan.passthrough_bits,
        scan.audio_bits.to_bits(),
        scan.transcode_count,
        scan.largest_audio_bitrate,
        scan.empty_bits.to_bits(),
        scan.sources
    )
}

/// What a Blu-ray's titles encoded in HD (or SD H.264) are worked out of, for [`hd_about`].
pub(super) struct HdSums {
    pub(super) video_seconds: f64,
    pub(super) audio_bits: f64,
    pub(super) passthrough_bits: f64,
    pub(super) wrap_bytes: f64,
    pub(super) room_kbps: u32,
    /// The files encoded ([`hd_sources`]).
    pub(super) sources: u64,
}

/// The key of the rate of a Blu-ray's titles encoded in HD (or SD H.264): the disc's, the bits of the disc the titles have
/// (`room`, nothing taken off) and `sums`.
pub(super) fn hd_about(project: &Project, room: u64, sums: &HdSums) -> String {
    format!(
        "hd {} {room} {:x} {:x} {:x} {:x} {} {:016x}",
        disc_about(project),
        sums.video_seconds.to_bits(),
        sums.audio_bits.to_bits(),
        sums.passthrough_bits.to_bits(),
        sums.wrap_bytes.to_bits(),
        sums.room_kbps,
        sums.sources
    )
}

/// `mark` with the name, the size and the time of the file at `path` ([`disccraft_transcode::file_stamp`]; nothing of one
/// that cannot be read), so that another file of the same length has another key.
pub(super) fn with_file(mark: u64, path: &Path) -> u64 {
    let (size, time) = disccraft_transcode::file_stamp(path).unwrap_or((0, 0));
    let mark = super::fnv1a64(path.as_os_str().as_encoded_bytes(), mark);
    let mark = super::fnv1a64(&size.to_le_bytes(), mark);
    super::fnv1a64(&time.to_le_bytes(), mark)
}

/// The files of the timelines of `project` that `which` takes encoded on a Blu-ray in HD (all but those `kept` as they are
/// and those with a rate of their own) and of its slideshows, as a mark ([`with_file`]).
pub(super) fn hd_sources(
    project: &Project,
    kept: &dyn Fn(&Path) -> Option<u64>,
    which: &dyn Fn(&Timeline) -> bool,
) -> u64 {
    let mut mark = super::FNV_OFFSET;
    for timeline in project
        .timelines
        .values()
        .filter(|timeline| which(timeline))
    {
        for video in timeline.videos() {
            let Ok(path) = super::asset_path(project, video) else {
                continue;
            };
            // (M6.1650: not the black a timeline of sound alone was given: the project's own has no file there, and the
            // black of a title the Blu-ray build encodes is not written.)
            let black = super::is_built_black(&path);
            if !black
                && kept(&path).is_none()
                && super::fixed_video_bitrate(project, video).is_none()
            {
                mark = with_file(mark, &path);
            }
        }
    }
    with_slides(project, mark)
}

/// `mark` with the pictures of the slideshows of `project`.
pub(super) fn with_slides(project: &Project, mut mark: u64) -> u64 {
    for slideshow in project.slideshows.values() {
        for slide in &slideshow.slides {
            if let Ok(path) = super::asset_path(project, slide.asset) {
                mark = with_file(mark, &path);
            }
        }
    }
    mark
}

/// M6.1616: how a disc that came out larger than the project's can be made again so that it fits ([`disc_fit`]): what it
/// came out too large by, what is taken off for it, and the rate of the video DiscCraft converts at a rate of its own
/// before and after (bits a second, as the estimate has it; 0 where it has none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscFit {
    /// What the disc took more than its capacity, bytes.
    pub over_bytes: u64,
    /// What is taken off the room the titles have, all in all (with what was taken off before), bytes.
    pub taken_off: u64,
    /// The rate before, bits a second.
    pub bitrate_before: u32,
    /// The rate after.
    pub bitrate_after: u32,
    /// The keys of the budgets of the build and the estimate ([`Watch`]).
    keys: Vec<String>,
}

impl DiscFit {
    /// Keeps what is taken off for the project as it is, for every build, estimate and check that follow (until the project
    /// changes, or [`forget_fit`]).
    pub fn remember(&self) {
        let mut mark = super::FNV_OFFSET;
        for key in &self.keys {
            mark = super::fnv1a64(key.as_bytes(), mark);
        }
        mark = super::fnv1a64(&self.taken_off.to_le_bytes(), mark);
        // (A plan of the same bytes after one was taken back has another mark.)
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let nanos = now.map_or(0, |since| since.as_nanos());
        mark = super::fnv1a64(&nanos.to_le_bytes(), mark);
        let value = format!("{} {mark:016x}", self.taken_off);
        for key in &self.keys {
            disccraft_transcode::remember_answer(KIND, key, &value);
        }
    }

    /// A plan of these numbers for no budget: [`DiscFit::remember`] keeps nothing (for the tests of what shows one).
    #[doc(hidden)]
    #[must_use]
    pub fn for_tests(
        over_bytes: u64,
        taken_off: u64,
        bitrate_before: u32,
        bitrate_after: u32,
    ) -> Self {
        Self {
            over_bytes,
            taken_off,
            bitrate_before,
            bitrate_after,
            keys: Vec::new(),
        }
    }
}

/// M6.1616: how `project`, whose disc came out `over_bytes` larger than its capacity, can be made again so that it fits,
/// with the keys of the budgets worked out since the [`Watch`] this thread holds began (the build's): what the estimate
/// says the disc takes falls by that and half a percent of the capacity more when that much more (and, when the rates
/// do not fall as much as what is taken off, more) is taken off the room of the titles than was. `None` where that does not
/// make it fit: no title is converted at a rate DiscCraft works out (a disc of video that goes on as it is and of rates
/// the user chose), the rates are at their least, or the titles do not fit at all. Works out the estimate a few times:
/// for the end of a build, not the window's thread.
#[must_use]
pub fn disc_fit(project: &Project, over_bytes: u64) -> Option<DiscFit> {
    let capacity = project.settings.capacity.bytes();
    // (What the build took off, and the keys of its rates.)
    let built = Watch::keys();
    let before = Watch::taken_off();
    let needed = over_bytes.saturating_add(capacity / 200);
    // (Each file is asked about once for all the estimates: no file changes in the middle of them.)
    let _look = disccraft_transcode::OneLook::new();
    // (M6.1658: each slideshow counted as much as its pictures may take at each rate, rendered at the build's or not.)
    let _shows = super::ShowsIn::new(None);
    let watch = Watch::new();
    // (The keys of the rates are the same whatever is taken off: they are seen once, with the rates of the build.)
    let (first, counted) = {
        let _trial = Trial::new(before);
        look_at_rates(project)?
    };
    // (Nothing is converted at a rate DiscCraft works out. M6.1658: but the HD titles of an SD Blu-ray, which the SD
    // titles' budget shares the disc with: one of them alone had no plan, as its seconds are not the SD titles'.)
    let hd_titles = |taken: u64| {
        let _trial = Trial::new(taken);
        hd_on_sd_rate(&counted)
    };
    let own = first.transcode_seconds > 0.0;
    let hd_before = (!own).then(|| hd_titles(before)).flatten();
    if !own && hd_before.is_none() {
        return None;
    }
    let (taken, now) = lowered(&counted, (before, needed), &first)?;
    // (Of HD titles alone, their rates: the SD budget's says nothing of them.)
    let (bitrate_before, bitrate_after) = match hd_before {
        Some(rate) => (rate, hd_titles(taken).unwrap_or(rate)),
        None => (first.video_bitrate, now.video_bitrate),
    };
    let mut keys: BTreeSet<String> = built.into_iter().collect();
    keys.extend(Watch::keys());
    drop(watch);
    Some(DiscFit {
        over_bytes,
        taken_off: taken,
        bitrate_before,
        bitrate_after,
        keys: keys.into_iter().collect(),
    })
}

/// M6.1658: the rate (bit/s) the HD titles of an SD Blu-ray `project` are encoded at, when they encode video (one whose clips
/// go on the disc as they are has no rate worked out): `None` without.
fn hd_on_sd_rate(project: &Project) -> Option<u32> {
    if !crate::has_hd_on_sd(project) {
        return None;
    }
    let budget = super::hd_budget::hd_budget(project).ok().flatten()?;
    (budget.video_seconds > 0.0).then(|| budget.target_kbps.saturating_mul(1000))
}

/// What [`disc_fit`] takes off the room of the titles of `project`, more than the `before` the build took, so that the
/// estimate falls from `first` (at `before`) by `needed`, and the estimate then; `None` where nothing does. M6.1622:
/// rates at their most (a DVD's 8 Mbit/s, or what the sound leaves the video; an HD format's usual rate up to what its
/// room raises it to, and its highest) do not fall until the room is less than the titles take at them: where an
/// estimate does not fall, twice as much is taken off next (it gave up there, and a disc that came out too large at its
/// highest rate had no Build Again to Fit). What falls by more than a step of the room (half a percent of the capacity)
/// more than is needed is brought nearer ([`nearer`]). M6.1636: where the estimate fails (what is taken off leaves the
/// titles less room than they take at their least rate) or the capacity is reached, what is tried next is halfway between
/// the most that did not make it fall by as much as is needed and that, and nothing past it: it gave up there, and twice
/// as much taken off could go from too little to too much at once (a disc whose capacity is about twice what is on it,
/// larger than two layers). Where nothing falls, the tries run out.
fn lowered(
    project: &Project,
    (before, needed): (u64, u64),
    first: &super::Estimate,
) -> Option<(u64, super::Estimate)> {
    let capacity = project.settings.capacity.bytes();
    let fell = |now: &super::Estimate| first.estimated_bytes.saturating_sub(now.estimated_bytes);
    let mut taken = before.saturating_add(needed);
    let mut last = first.estimated_bytes;
    // (The most taken off that did not make it fall by as much as is needed, and how much it fell.)
    let mut short = (before, 0);
    // (M6.1636: the least taken off at which the estimate failed, or the capacity.)
    let mut failed: Option<u64> = None;
    let mut doubled = false;
    for tries in 1..=MOST_TRIES {
        let found = (taken < capacity)
            .then(|| estimate_at(project, taken))
            .flatten();
        let Some(now) = found else {
            let high = taken.min(capacity);
            failed = Some(high);
            taken = halfway(short.0, high)?;
            continue;
        };
        let fallen = fell(&now);
        if fallen >= needed {
            // (Brought nearer only after twice as much was taken off: else each try took off what the one before
            // lacked, and an HD rate that falls by more than is needed falls in steps of its own, as far with less.)
            let left = if doubled { MOST_TRIES - tries } else { 0 };
            return Some(nearer(project, (short, (taken, now)), (needed, fell), left));
        }
        short = (taken, fallen);
        // The rates do not fall: at their most, at their least, or nothing that is converted has its rate worked out
        // (at the least, the estimate fails or the capacity is reached).
        let more = if now.estimated_bytes < last {
            needed - fallen
        } else {
            doubled = true;
            taken.saturating_sub(before)
        };
        last = now.estimated_bytes;
        taken = taken.saturating_add(more);
        if let Some(failed) = failed
            && taken >= failed
        {
            taken = halfway(short.0, failed)?;
        }
    }
    None
}

/// M6.1636: what is halfway between `low` and `high` (`low` below it), `None` when nothing is.
fn halfway(low: u64, high: u64) -> Option<u64> {
    let half = low.checked_add(high.checked_sub(low)? / 2)?;
    (half > low).then_some(half)
}

/// M6.1622: `over` (what is taken off, and the estimate then), which makes the estimate fall by `needed` or more
/// (`fell`), with less taken off where that is so by more than a step of the room more than is needed, in `tries`
/// estimates at most: between `short` (what is taken off, and the fall), which does not, and it. Each try is where the
/// fall would be as much as is needed: on the line through the two where `short` fell too, else as far below `over` as
/// it fell more than is needed (the estimate falls about as much as is taken off once it falls), else halfway.
fn nearer(
    project: &Project,
    (mut short, (mut over, mut found)): ((u64, u64), (u64, super::Estimate)),
    (needed, fell): (u64, impl Fn(&super::Estimate) -> u64),
    tries: usize,
) -> (u64, super::Estimate) {
    let step = project.settings.capacity.bytes() / 200;
    for _ in 0..tries {
        let fallen = fell(&found);
        if fallen.saturating_sub(needed) <= step || over.saturating_sub(short.0) <= step {
            break;
        }
        let (low, low_fell) = short;
        let guess = if low_fell > 0 && fallen > low_fell {
            // `as` saturates; within the two.
            let part = (needed - low_fell) as f64 / (fallen - low_fell) as f64;
            low.saturating_add(((over - low) as f64 * part).ceil() as u64)
        } else {
            over.saturating_sub(fallen - needed)
        };
        let guess = if guess > low && guess < over {
            guess
        } else {
            low + (over - low) / 2
        };
        match estimate_at(project, guess) {
            Some(now) if fell(&now) >= needed => (over, found) = (guess, now),
            Some(now) => short = (guess, fell(&now)),
            None => short = (guess, low_fell),
        }
    }
    (over, found)
}

/// The estimate of `project` with `bytes` taken off the room of its titles.
fn estimate_at(project: &Project, bytes: u64) -> Option<super::Estimate> {
    let _trial = Trial::new(bytes);
    super::estimate(project).ok()
}

/// The estimate of `project` as the estimate and the project's check count it ([`crate::counted_on_the_disc`]: without what is
/// left off the disc, with the hidden titles the build adds), and that project, after the rates of the project as it is and
/// of the one the build starts from ([`crate::of_the_disc`]), so that their keys are seen. M6.1633: the plan's estimates
/// were of the project as it is, which counted no hidden title: of a Blu-ray with a video in place of a parental chapter
/// they took what is taken off from fewer seconds than the build does, and the rate before was not the estimate's.
fn look_at_rates(project: &Project) -> Option<(super::Estimate, Project)> {
    // (M6.1736: the SD budget only of a disc whose build takes it: a Blu-ray that encodes its titles itself takes its own.)
    let rates_of = |project: &Project| {
        if !project.settings.bd_encodes_titles() {
            let _ = super::budget(project);
        }
        let _ = super::hd_budget::hd_budget(project);
    };
    rates_of(project);
    let counted = match crate::of_the_disc(project) {
        Ok((disc, _)) => {
            rates_of(&disc);
            let _ = super::estimate(&disc);
            crate::with_parental_titles(disc).ok()
        }
        Err(_) => None,
    };
    let counted = counted.unwrap_or_else(|| project.clone());
    rates_of(&counted);
    Some((super::estimate(&counted).ok()?, counted))
}

/// M6.1616: takes back the lower rate a plan ([`DiscFit::remember`]) gave `project` as it is now: the next estimate, check
/// and build work out the usual rates again (and the titles are converted at them again). Says whether there was one.
pub fn forget_fit(project: &Project) -> bool {
    let _look = disccraft_transcode::OneLook::new();
    let _watch = Watch::new();
    let _ = look_at_rates(project);
    let marks = Watch::marks();
    for mark in &marks {
        disccraft_transcode::remember_answer(FORGOTTEN, mark, "1");
    }
    !marks.is_empty()
}

#[cfg(test)]
mod tests {
    use super::{DiscFit, FORGOTTEN, KIND, Trial, Watch};
    use crate::DvdError;
    use disccraft_project::{BdVideo, Capacity, DiscKind, Project};
    use std::error::Error;
    use std::path::Path;

    /// The keys of the rates `work` works out, and the marks of the plans they took.
    fn seen(work: impl FnOnce()) -> (Vec<String>, Vec<String>) {
        let watch = Watch::new();
        work();
        let seen = (Watch::keys(), Watch::marks());
        drop(watch);
        seen
    }

    /// A plan that takes `bytes` off for `keys`.
    fn plan(keys: Vec<String>, bytes: u64) -> DiscFit {
        DiscFit {
            over_bytes: 1,
            taken_off: bytes,
            bitrate_before: 0,
            bitrate_after: 0,
            keys,
        }
    }

    /// A project of a disc of `kind` that holds `bytes`, of one timeline of the file `path`.
    fn project(path: &Path, kind: DiscKind, bytes: u64) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = BdVideo::Hd720p59;
        project.settings.capacity = Capacity::Custom { bytes };
        let asset = project.add_asset(path)?;
        project.add_timeline(asset, None)?;
        Ok(project)
    }

    /// `project` with its files at `path`.
    fn with_path(project: &Project, path: &Path) -> Project {
        let mut changed = project.clone();
        for asset in changed.assets.values_mut() {
            asset.path = path.to_string_lossy().into_owned();
        }
        changed
    }

    /// `project` for a disc that holds `bytes`.
    fn with_capacity(project: &Project, bytes: u64) -> Project {
        let mut changed = project.clone();
        changed.settings.capacity = Capacity::Custom { bytes };
        changed
    }

    /// `rate` of `project` with nothing taken off, whatever is remembered.
    fn plain<T>(rate: impl FnOnce() -> T) -> T {
        let _trial = Trial::new(0);
        rate()
    }

    /// M6.1616: what a plan took off a DVD's room lowers the rate of the titles of the project as it was, by that much over
    /// their length; nothing is taken off for another file of the same length, the same file once it changed, a disc of
    /// another size, an answer that is no plan's (damaged, or as large as the disc), or a plan taken back.
    #[test]
    fn what_is_taken_off_lowers_the_rate_of_that_project_alone() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fit-keys")?;
        let (film, other) = (dir.join("film.mp4"), dir.join("other.mp4"));
        std::fs::write(&film, b"film")?;
        std::fs::write(&other, b"film")?;
        // (80 minutes each.)
        let probe = |_path: &Path| Ok::<f64, DvdError>(4800.0);
        let rate = |project: &Project| -> Result<u32, DvdError> {
            Ok(super::super::budget_with_probe(project, &probe)?.video_bitrate)
        };
        let capacity = 4_400_000_123;
        let project = project(&film, DiscKind::Dvd, capacity)?;
        let usual = rate(&project)?;
        assert!((5_000_000..8_000_000).contains(&usual), "{usual}");
        let (keys, _) = seen(|| assert!(rate(&project).is_ok()));
        assert_eq!(keys.len(), 1, "{keys:?}");
        plan(keys.clone(), 100_000_000).remember();
        let lower = rate(&project)?;
        // 100 MB over 80 minutes is 167 kbit/s (taken off in steps of half a percent of the disc: 22 MB).
        assert!(
            (160_000..210_000).contains(&(usual - lower)),
            "{usual} → {lower}"
        );
        assert_eq!(plain(|| rate(&project))?, usual);

        for (changed, why) in [
            (with_path(&project, &other), "another file"),
            (
                with_capacity(&project, capacity + 50_000_000),
                "another size",
            ),
        ] {
            assert_eq!(rate(&changed)?, plain(|| rate(&changed))?, "{why}");
        }
        // The file changed (as large as it was).
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&film, b"FILM")?;
        assert_eq!(rate(&project)?, usual, "the file changed");
        std::fs::write(&film, b"film")?;
        let (keys, _) = seen(|| assert!(rate(&project).is_ok()));
        for answer in ["many", &format!("{capacity} 0123"), "100000000"] {
            disccraft_transcode::remember_answer(KIND, &keys[0], answer);
            assert_eq!(rate(&project)?, usual, "{answer}");
        }
        plan(keys, 100_000_000).remember();
        let (_, marks) = seen(|| assert!(rate(&project).is_ok()));
        assert_eq!(rate(&project)?, lower);
        assert_eq!(marks.len(), 1, "{marks:?}");
        disccraft_transcode::remember_answer(FORGOTTEN, &marks[0], "1");
        assert_eq!(rate(&project)?, usual, "taken back");
        Ok(())
    }

    /// M6.1616: and a Blu-ray's titles encoded in HD, whose rate falls in its steps of 500 kbit/s.
    #[test]
    fn what_is_taken_off_lowers_the_rate_of_titles_in_hd() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fit-keys-hd")?;
        let (film, other) = (dir.join("film.mp4"), dir.join("other.mp4"));
        let probe = |_path: &Path| Ok::<f64, DvdError>(3600.0);
        let rate = |project: &Project| -> Result<u32, Box<dyn Error>> {
            let budget = super::super::hd_budget::hd_budget_with_probe(project, &probe)?;
            Ok(budget.ok_or("no HD budget")?.target_kbps)
        };
        let capacity = 4_000_000_321;
        let project = project(&film, DiscKind::BluRay, capacity)?;
        let usual = rate(&project)?;
        assert!((5_000..12_000).contains(&usual), "{usual}");
        let (keys, _) = seen(|| assert!(rate(&project).is_ok()));
        assert_eq!(keys.len(), 1, "{keys:?}");
        // 400 MB over an hour: 889 kbit/s.
        plan(keys, 400_000_000).remember();
        let lower = rate(&project)?;
        assert!(
            (500..=1_500).contains(&(usual - lower)),
            "{usual} → {lower}"
        );
        let another = with_path(&project, &other);
        assert_eq!(rate(&another)?, plain(|| rate(&another))?);
        Ok(())
    }

    /// M6.1622: a disc whose rate is at its most, with room to spare, that came out too large all the same is made to
    /// fit at a lower rate: it had no plan (the estimate did not fall at the first that was tried). A DVD at 8 Mbit/s
    /// (a minute of slides on 66 MB: the estimate is 62.7 MB of the 63.4 MB its titles may take) falls by about as much
    /// as is needed, and so does an HD Blu-ray at its usual H.264 rate, below what its room would raise it to (on 105
    /// MB), in its steps of 500 kbit/s.
    #[test]
    fn a_rate_at_its_most_is_lowered_too() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fit-most")?;
        let picture = dir.join("slide.png");
        let png = disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]);
        std::fs::write(&picture, png)?;
        let mut project = Project::default();
        let show = project.add_slideshow(None)?;
        let asset = project.add_asset(&picture)?;
        let minute = disccraft_project::Tick(254_016_000_000 * 60);
        project.add_slide(show, asset, minute)?;
        let mut hd = project.clone();
        project.settings.capacity = Capacity::Custom { bytes: 66_000_000 };
        hd.settings.kind = DiscKind::BluRay;
        hd.settings.bd_video = BdVideo::Hd720p59;
        hd.settings.capacity = Capacity::Custom { bytes: 105_000_000 };
        for (project, most, step) in [(&project, 8_000_000, 330_000), (&hd, 12_000_000, 525_000)] {
            let usual = super::super::estimate(project)?;
            assert_eq!(usual.video_bitrate, most);
            let over = 300_000;
            let needed = over + step;
            let fit = super::disc_fit(project, over).ok_or("no plan")?;
            assert!(fit.bitrate_after < most, "{fit:?}");
            fit.remember();
            let lower = super::super::estimate(project)?;
            assert_eq!(
                (lower.video_bitrate, lower.fitted_bytes),
                (fit.bitrate_after, fit.taken_off)
            );
            let fell = usual.estimated_bytes - lower.estimated_bytes;
            let most_fell = needed
                + if most == 8_000_000 {
                    2 * step
                } else {
                    4_000_000
                };
            assert!((needed..most_fell).contains(&fell), "{fell}: {fit:?}");
        }
        Ok(())
    }

    /// M6.1633: the plan of a Blu-ray whose title has a video in place of a chapter is worked out of the estimate as the
    /// window's has it ([`crate::counted_on_the_disc`]: with the hidden title the build adds and shares the disc's room
    /// with): its rate before is that estimate's, and what it takes off makes that estimate fall by what is needed. It was
    /// worked out of the project as it is, whose title alone had the room: its rate before was twice the build's.
    #[test]
    fn a_plan_counts_the_titles_the_build_adds() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fit-parental")?;
        let (film, other) = (dir.join("film.m2v"), dir.join("other.m2v"));
        disccraft_test_support::made::video(&film)?;
        disccraft_test_support::made::video(&other)?;
        // (M6.1735: of 7 MB, where the SD videos are above their least rate after the plan too.)
        let capacity = 7_000_000;
        let mut project = project(&film, DiscKind::BluRay, capacity)?;
        let alternative = project.add_asset(&other)?;
        let timeline = *project.timelines.keys().next().ok_or("no timeline")?;
        project.add_chapter(timeline, disccraft_project::Tick(254_016_000_000 * 3), None)?;
        let found = project.timelines.get_mut(&timeline).ok_or("no timeline")?;
        found.parental_chapters = vec![disccraft_project::ParentalChapter {
            chapter: 1,
            level: 4,
            alternative,
        }];
        let (counted, _) = crate::counted_on_the_disc(&project)?;
        assert_eq!(counted.timelines.len(), 2);
        let usual = super::super::estimate(&counted)?;
        let alone = super::super::estimate(&project)?;
        assert!(
            alone.video_bitrate > usual.video_bitrate,
            "{alone:?} {usual:?}"
        );
        let over = 300_000;
        let fit = super::disc_fit(&project, over).ok_or("no plan")?;
        assert_eq!(fit.bitrate_before, usual.video_bitrate, "{fit:?}");
        fit.remember();
        let lower = super::super::estimate(&counted)?;
        assert_eq!(lower.video_bitrate, fit.bitrate_after, "{fit:?}");
        let fell = usual.estimated_bytes - lower.estimated_bytes;
        assert!(fell >= over + capacity / 200, "{fell}: {fit:?}");
        assert!(super::forget_fit(&project));
        // (M6.1735: of 6 MB, the build makes the SD videos at their least rate, 2.5 Mbit/s, at any rate the plan could go
        // to: it has none. It took them below that, and the disc made again was as large as before.)
        let small = with_capacity(&project, 6_000_000);
        let none = super::disc_fit(&small, over);
        assert!(none.is_none(), "{none:?}");
        Ok(())
    }

    /// M6.1636: a plan is found where twice as much taken off goes at once from what leaves the rate at its most to what
    /// leaves the titles too little room for their least rate (the estimate fails), or past the capacity: it tries between
    /// the two. It gave up there: a minute of slides at 8 Mbit/s on a DVD of about twice the room it takes (as a disc larger
    /// than two layers may have), by what is needed that goes from just below where the estimate falls to past where it
    /// fails (on 124 MB), or past the capacity (on 140 MB), in one doubling.
    #[test]
    fn a_plan_is_found_between_too_little_and_too_much() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("fit-between")?;
        let picture = dir.join("slide.png");
        let png = disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]);
        std::fs::write(&picture, png)?;
        let mut project = Project::default();
        let show = project.add_slideshow(None)?;
        let asset = project.add_asset(&picture)?;
        project.add_slide(show, asset, disccraft_project::Tick(254_016_000_000 * 60))?;
        for capacity in [124_000_000, 140_000_000] {
            project.settings.capacity = Capacity::Custom { bytes: capacity };
            let usual = super::super::estimate(&project)?;
            assert_eq!(usual.video_bitrate, 8_000_000);
            // The least taken off for which `found` is so, by halves (it is so of all that is more).
            let least = |found: &dyn Fn(Option<super::super::Estimate>) -> bool| {
                let (mut low, mut high) = (0, capacity);
                while high - low > 1_000 {
                    let half = low + (high - low) / 2;
                    if found(super::estimate_at(&project, half)) {
                        high = half;
                    } else {
                        low = half;
                    }
                }
                high
            };
            let falls =
                least(&|now| now.is_none_or(|now| now.estimated_bytes < usual.estimated_bytes));
            let fails = least(&|now| now.is_none());
            let needed = (falls - 1_000) / 64;
            let past = (2 * 64 * needed).min(capacity + 1);
            assert!(
                falls < fails && past >= fails.min(capacity) && needed > capacity / 200,
                "falls at {falls}, fails at {fails}"
            );
            let over = needed - capacity / 200;
            let fit = super::disc_fit(&project, over).ok_or("no plan")?;
            assert!(fit.bitrate_after < 8_000_000, "{fit:?}");
            fit.remember();
            let lower = super::super::estimate(&project)?;
            assert_eq!(lower.video_bitrate, fit.bitrate_after, "{fit:?}");
            let fell = usual.estimated_bytes - lower.estimated_bytes;
            assert!(fell >= needed, "{fell}: {fit:?}");
            assert!(super::forget_fit(&project));
        }
        Ok(())
    }
}
