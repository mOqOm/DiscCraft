//! M6.1658: what the slideshows' pictures take of the disc in the estimate. The budget gives a show's seconds the titles'
//! rate (M6.874, M6.1430), and the estimate counted them so; but a slide held still takes much less than a moving video at
//! that rate (a minute of a slide of noise held on a DVD at 8 Mbit/s came out 24.0 MB of the 60.0 counted, on an HD
//! Blu-ray in 720p at 23 Mbit/s 46.0 MB of 172.5): the estimate of a disc that held a show said it was more than its
//! capacity. The estimate counts each show as much as its pictures may take ([`disccraft_transcode::slideshow::ShowRoom`],
//! measured), or, rendered into the cache it is told of ([`ShowsIn`]), as large as they came out; one not rendered no more
//! than the budget gives it (M6.1662: one rendered larger than that, as large as it came out). The budget's rates are as
//! before (it gives a show's seconds the titles' rate), and nothing is converted again.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use disccraft_project::{BdVideo, DiscKind, Project, Slideshow};
use disccraft_transcode::hd::{HdCodec, HdOptions};
use disccraft_transcode::slideshow::{ShowRoom, show_room, show_room_hd};

use super::hd_budget::HdBudget;
use super::{
    Budget, hd_slideshow_files, hd_slideshow_key, hd_slideshow_made, show_transition,
    slides_in_fields, slideshow_cache_key, slideshow_files, slideshow_inputs, slideshow_options,
    slideshow_seconds,
};

thread_local! {
    /// The cache this thread's estimates find rendered shows in ([`ShowsIn`]).
    static SHOWS_IN: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// M6.1658: while it is kept, the estimates of this thread (the disc's usage, the project's check) count a slideshow that is
/// rendered into `cache_dir` for the project as it is now (File ▸ Render ▸ Slideshow, or a build that made it) as large as
/// its pictures came out; one that is not, as much as they may take. `None`: none is looked for (the plan of a disc built
/// again to fit counts every show alike at each rate it tries).
#[must_use = "it holds only while it is kept"]
pub struct ShowsIn {
    before: Option<PathBuf>,
}

impl ShowsIn {
    /// Looks for rendered shows in `cache_dir` until it is dropped.
    pub fn new(cache_dir: Option<&Path>) -> Self {
        let now = cache_dir.map(Path::to_path_buf);
        let before = SHOWS_IN.with(|shows| shows.replace(now));
        Self { before }
    }
}

impl Drop for ShowsIn {
    fn drop(&mut self) {
        let before = self.before.take();
        SHOWS_IN.with(|shows| {
            shows.replace(before);
        });
    }
}

/// The cache to look in, if any.
fn shows_in() -> Option<PathBuf> {
    SHOWS_IN.with(|shows| shows.borrow().clone())
}

/// The bytes the estimate counts less for the slideshows of a DVD or an SD Blu-ray in MPEG-2 than `budget`'s video rate
/// gives their seconds (as the budget counts them); less than none, more ([`shows_less`]).
pub(super) fn sd_shows_less(project: &Project, budget: &Budget) -> i64 {
    let rate = budget.video_bitrate;
    if rate == 0 {
        return 0;
    }
    let cache = shows_in();
    let options = slideshow_options(project, budget);
    let fields = slides_in_fields(project);
    let made = |show: &Slideshow| {
        let dir = cache.as_deref()?;
        let key = slideshow_cache_key(project, show, budget).ok()?;
        let [video, sound, whole] = slideshow_files(dir, &key);
        (sound.is_file() && whole.is_file())
            .then(|| std::fs::metadata(&video).ok().map(|meta| meta.len()))
            .flatten()
    };
    let room = |show: &Slideshow| {
        let slides = slideshow_inputs(project, show).ok()?;
        show_room(&slides, show_transition(show), (&options, fields)).ok()
    };
    let dvd = project.settings.kind == DiscKind::Dvd;
    shows_less(project, f64::from(rate) / 8.0, &|show| {
        let room = room(show);
        let (video, made) = match made(show) {
            Some(bytes) => (bytes, true),
            None => (room.map(|room| room.most_bytes(rate))?, false),
        };
        // (On a DVD, a pack of each group: [`GROUP_PACK`].)
        let packs = match (dvd, room) {
            (true, Some(room)) => room.groups.saturating_add(room.black_groups),
            _ => 0,
        };
        Some((video.saturating_add(packs.saturating_mul(GROUP_PACK)), made))
    })
}

/// M6.1658: what a DVD's show takes beside its streams in each group of pictures, more than the estimate's multiplexing
/// counts ([`super::mux_bytes`], which counts full packs): a pack, for the last video and sound packs of the group's VOBU,
/// which are filled only in part. Of small pictures it was seen: a show of a slide of 5 seconds and 55 of black (101
/// groups, a VOBU each) came out 112,798 bytes larger than its streams were counted with it, of 60 seconds of 6 slides of
/// a test pattern (102 groups) 47,338 bytes.
const GROUP_PACK: u64 = 2048;

/// The bytes of video the estimate counts less for the slideshows of a Blu-ray whose titles are encoded (HD, or SD as
/// H.264) than `hd`'s target rate gives their seconds, as the budget counts them (with what the encoder makes more of it,
/// [`HdBudget::over`]); before the transport stream's packets. Less than none, more ([`shows_less`]).
pub(super) fn hd_shows_less(project: &Project, hd: &HdBudget) -> i64 {
    let Some(options) = show_hd_options(project, hd) else {
        return 0;
    };
    let rate = options.target_kbps.saturating_mul(1000);
    if rate == 0 {
        return 0;
    }
    let cache = shows_in();
    let made = |show: &Slideshow| {
        let dir = cache.as_deref()?;
        let seed = hd_slideshow_key(project, show, &options).ok()?;
        let (es, index) = hd_slideshow_files(dir, seed);
        hd_slideshow_made(&es, &index, &options)
            .then(|| std::fs::metadata(&es).ok().map(|meta| meta.len()))
            .flatten()
    };
    let room = |show: &Slideshow| -> Option<ShowRoom> {
        let slides = slideshow_inputs(project, show).ok()?;
        show_room_hd(&slides, show_transition(show), &options).ok()
    };
    let budget_rate = f64::from(hd.target_kbps) * 1000.0 * hd.over / 8.0;
    shows_less(project, budget_rate, &|show| match made(show) {
        Some(bytes) => Some((bytes, true)),
        None => room(show).map(|room| (room.most_bytes(rate), false)),
    })
}

/// What the shows of `project` that have slides take less than `bytes_a_second` of their seconds, each `counted` (`None`:
/// as the seconds; a show whose files cannot be read is counted so), with whether it is the size of the show made. One not
/// made takes no more than its seconds; M6.1662: one made larger than them takes as much more (less than none). It was
/// counted as its seconds: the estimate of a disc whose show came out larger than the rate gives it (Pan & Zoom of HD
/// MPEG-2 at 32 Mbit/s, or a slide of noise at a low rate) was less than the disc once it was made too, by 6 %.
fn shows_less(
    project: &Project,
    bytes_a_second: f64,
    counted: &dyn Fn(&Slideshow) -> Option<(u64, bool)>,
) -> i64 {
    let shows = project.slideshows.values();
    shows
        .filter(|show| !show.slides.is_empty())
        .filter_map(|show| {
            let seconds = slideshow_seconds(project, show).ok()?;
            let full = seconds * bytes_a_second;
            let (counted, made) = counted(show)?;
            let less = full - counted as f64;
            // `as` saturates; bytes of a disc.
            (full.is_finite() && (made || less > 0.0)).then_some(less as i64)
        })
        .fold(0, i64::saturating_add)
}

/// `bytes` less `less` ([`shows_less`]; less than none, more).
pub(super) fn less_by(bytes: u64, less: i64) -> u64 {
    if less < 0 {
        bytes.saturating_add(less.unsigned_abs())
    } else {
        bytes.saturating_sub(less.unsigned_abs())
    }
}

/// The options a slideshow's pictures are encoded with on a Blu-ray whose titles are encoded, at `hd`'s rates: those of the
/// build's (`disccraft_bd`'s title options of a show, in the project's format and codec and shape, at the width the format
/// is coded at); `None` for a disc whose shows are a DVD's.
fn show_hd_options(project: &Project, hd: &HdBudget) -> Option<HdOptions> {
    let settings = &project.settings;
    let video = settings.bd_video;
    let mpeg2 = settings.bd_codec.mpeg2(video);
    let codec = if mpeg2 { HdCodec::Mpeg2 } else { HdCodec::H264 };
    let (target_kbps, max_kbps) = hd.rates_for(video, mpeg2);
    let options = |(width, height): (u32, u32), (fps_num, fps_den), interlaced, wide| HdOptions {
        width: video.video_width().unwrap_or(width),
        height,
        fps_num,
        fps_den,
        target_kbps,
        max_kbps,
        codec,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        interlaced,
        wide,
        preset: Default::default(),
    };
    if let Some((width, height, fps_num, fps_den)) = video.hd() {
        let interlaced = codec == HdCodec::H264 && video.interlaced();
        return Some(options(
            (width, height),
            (fps_num, fps_den),
            interlaced,
            false,
        ));
    }
    if !video.is_sd() || (video == BdVideo::Sd && !settings.bd_sd_h264()) {
        return None;
    }
    let (size, rate) = video.coded(settings.standard);
    Some(options(
        size,
        rate,
        codec == HdCodec::H264,
        settings.widescreen,
    ))
}
