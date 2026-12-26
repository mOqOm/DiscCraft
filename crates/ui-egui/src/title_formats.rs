//! M6.1412: the Blu-ray format each asset's titles are made in, as the window shows it: found once and kept.
//!
//! Which format a title is made in can depend on what its video file is (`disccraft_build::asset_bd_video`: its frame
//! size and rate), and the window asked it of every title it drew, in every pass: for the rows of the Project panel, the
//! Timeline Viewer's timecodes, the Monitor's frame, Properties. Each question asked the system for the file's size and
//! time, and on a network drive or a disk that has gone to sleep one can take seconds: the window stood still. The
//! window's thread keeps what each file gives here with what it was found from (the disc's kind, format and TV standard,
//! the asset's kind and file), and finds it again only when one of those changes, when the media files being read have all
//! been read ([`files_read`]), and when the asset's file has changed ([`forget`]). Nor does it read a file to answer: one
//! still to be read is begun on a thread of its own and waited for as the others ([`began_reading`]), and its titles are
//! meanwhile in the disc's format (or the asset's own).
//!
//! M6.1414: what the file gives is not all: an SD video's title on an HD disc is SD only with nothing but such video in it.
//! Which clips are in which titles is found in one walk through them a pass at most ([`titles_changed`]), and the rule itself
//! is the build's (`disccraft_build::format_of_its_own`).
//!
//! M6.1415: a timeline whose first video clip an asset is counts its timecodes in the rate the asset is converted to
//! (`disccraft_build::asset_timecode_rate_by`): on a Blu-ray its format's, on an NTSC DVD by whether its file is film, kept
//! here in the same way; meanwhile its timelines count the disc's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use disccraft_project::{
    AssetId, AssetKind, BdVideo, DiscKind, FrameRate, Project, Tick, Timeline, TimelineId,
    VideoStandard,
};

/// The most answers kept; past it they are all found again (a project has fewer assets).
const MOST_KEPT: usize = 100_000;

/// What an answer was found from.
#[derive(Debug, PartialEq)]
struct Asked {
    /// The disc's kind, Blu-ray format and TV standard.
    disc: (DiscKind, BdVideo, VideoStandard),
    /// The asset's kind and its file; `None`: no such asset.
    asset: Option<(AssetKind, PathBuf)>,
}

impl Asked {
    fn of(project: &Project, asset: AssetId) -> Self {
        let settings = &project.settings;
        Self {
            disc: (settings.kind, settings.bd_video, settings.standard),
            asset: project
                .assets
                .get(&asset)
                .map(|found| (found.kind, found.media_file().into_owned())),
        }
    }

    /// Whether `project` and its asset `asset` are still as this was found from (without making another to compare).
    fn still(&self, project: &Project, asset: AssetId) -> bool {
        let settings = &project.settings;
        if self.disc != (settings.kind, settings.bd_video, settings.standard) {
            return false;
        }
        match (&self.asset, project.assets.get(&asset)) {
            (None, None) => true,
            (Some((kind, path)), Some(found)) => {
                *kind == found.kind && path.as_path() == &*found.media_file()
            }
            _ => false,
        }
    }
}

/// An answer kept.
struct Found<T> {
    /// What it was found from.
    asked: Asked,
    /// [`Kept::reads`] when it was found.
    reads: u64,
    /// What was found; `None`: the file was still to be read.
    found: Option<T>,
}

/// The answers of one question, by asset.
type Answers<T> = HashMap<AssetId, Found<T>>;

/// The assets of the clips behind each asset that starts titles (`disccraft_build::titles_clips_behind`).
type Behind = HashMap<AssetId, Vec<AssetId>>;

/// The answers this thread keeps.
#[derive(Default)]
struct Kept {
    /// What each asset's file gives (`disccraft_build::known_file_format`).
    formats: Answers<Option<BdVideo>>,
    /// M6.1415: whether each asset's file is film (`disccraft_build::known_film`), of those asked it.
    films: Answers<bool>,
    /// M6.1414: what is behind the first clip of the titles, for the project at an address with so many timelines, from
    /// when it is first asked until the pass ends or a command runs ([`titles_changed`]).
    behind: Option<(usize, usize, Rc<Behind>)>,
    /// How many times the media files being read have all been read ([`files_read`]).
    reads: u64,
    /// Whether an answer began reading a file since [`began_reading`] was last asked.
    began: bool,
}

thread_local! {
    /// The window's answers (each window is drawn on one thread; each test has its own).
    static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
}

/// The answer about asset `asset` of `project` among those `answers` picks, as kept, else as `find` finds it without reading
/// its file: `None` while it is still to be read.
fn kept<T: Copy>(
    answers: fn(&mut Kept) -> &mut Answers<T>,
    project: &Project,
    asset: AssetId,
    find: impl FnOnce() -> Option<T>,
) -> Option<T> {
    KEPT.with_borrow_mut(|kept| {
        let reads = kept.reads;
        if let Some(one) = answers(kept).get(&asset)
            && one.reads == reads
            && one.asked.still(project, asset)
        {
            return one.found;
        }
        // M6.1519: the file looked at once for it (it was three times: while the media files of a project are read, each
        // pass that draws the Flowchart's titles finds those not known yet again).
        let found = {
            let _look = disccraft_engine::OneLook::new();
            find()
        };
        kept.began |= found.is_none();
        let answers = answers(kept);
        if answers.len() >= MOST_KEPT {
            answers.clear();
        }
        let asked = Asked::of(project, asset);
        let _ = answers.insert(
            asset,
            Found {
                asked,
                reads,
                found,
            },
        );
        found
    })
}

/// What the file of asset `asset` of `project` gives alone, as kept, else found without reading it
/// (`disccraft_build::known_file_format`): `None` while it is still to be read too.
fn file_format(project: &Project, asset: AssetId) -> Option<BdVideo> {
    kept(
        |kept| &mut kept.formats,
        project,
        asset,
        || disccraft_build::known_file_format(project, asset),
    )
    .flatten()
}

/// The assets of the clips behind asset `asset` in the titles of `project` it starts, from the one walk through them kept.
fn clips_behind(project: &Project, asset: AssetId) -> Vec<AssetId> {
    KEPT.with_borrow_mut(|kept| {
        let (at, timelines) = (std::ptr::from_ref(project).addr(), project.timelines.len());
        if kept
            .behind
            .as_ref()
            .is_some_and(|(place, count, _)| (*place, *count) != (at, timelines))
        {
            kept.behind = None;
        }
        let (_, _, behind) = kept.behind.get_or_insert_with(|| {
            let behind = disccraft_build::titles_clips_behind(project);
            (at, timelines, Rc::new(behind))
        });
        behind.get(&asset).cloned().unwrap_or_default()
    })
}

/// [`disccraft_build::asset_bd_video`] of video asset `asset` of `project`, and whether an SD Blu-ray keeps it HD (as
/// `disccraft_build::hd_on_sd` has it of its titles): by the same rule (`disccraft_build::format_of_its_own`), from what is
/// kept of the files. While its file is still to be read, the disc's format (or the asset's own) and not kept HD.
pub(crate) fn asset_format(project: &Project, asset: AssetId) -> (BdVideo, bool) {
    let own = disccraft_build::format_of_its_own(
        project,
        asset,
        |id| file_format(project, id),
        |id| clips_behind(project, id),
    );
    (
        own.unwrap_or_else(|| project.asset_bd_video(asset)),
        own.is_some() && project.settings.bd_video.is_sd(),
    )
}

/// [`disccraft_build::asset_bd_video`], as kept ([`asset_format`]).
pub(crate) fn asset_bd_video(project: &Project, asset: AssetId) -> BdVideo {
    asset_format(project, asset).0
}

/// [`disccraft_build::title_bd_video`], as kept ([`asset_format`]).
pub(crate) fn title_bd_video(project: &Project, timeline: &Timeline) -> BdVideo {
    asset_bd_video(project, timeline.video)
}

/// [`disccraft_build::timeline_timecode_rate`], as kept: M6.1415, of its first video clip's rate
/// (`disccraft_build::timeline_timecode_rate_by`; the disc's while its file is still to be read).
pub(crate) fn timeline_timecode_rate(project: &Project, timeline: &Timeline) -> FrameRate {
    disccraft_build::timeline_timecode_rate_by(project, timeline, |asset| {
        disccraft_build::asset_timecode_rate_by(
            project,
            asset,
            || asset_bd_video(project, asset),
            |path| {
                kept(
                    |kept| &mut kept.films,
                    project,
                    asset,
                    || disccraft_build::known_film(path),
                )
            },
        )
    })
}

/// [`disccraft_build::timecode_rate_of`], as kept ([`asset_format`]).
pub(crate) fn timecode_rate_of(project: &Project, id: TimelineId) -> FrameRate {
    project.timeline(id).map_or_else(
        || disccraft_build::timecode_rate_without_video(project),
        |timeline| timeline_timecode_rate(project, timeline),
    )
}

/// [`disccraft_build::timeline_timecode`], as kept ([`asset_format`]).
pub(crate) fn timeline_timecode(project: &Project, id: TimelineId, t: Tick) -> String {
    disccraft_project::format_time_at(t, timecode_rate_of(project, id))
}

/// The media files being read have all been read (the window's `media_pending` is over): every answer is found again
/// when next asked, those found while a file was still to be read and those of a file read again.
pub(crate) fn files_read() {
    KEPT.with_borrow_mut(|kept| kept.reads = kept.reads.wrapping_add(1));
}

/// M6.1414: a command has run, or a pass is over: which clips are in which titles is asked again.
pub(crate) fn titles_changed() {
    KEPT.with_borrow_mut(|kept| kept.behind = None);
}

/// Asset `asset`'s file is another or has changed: its answer is found again when next asked.
pub(crate) fn forget(asset: AssetId) {
    KEPT.with_borrow_mut(|kept| {
        let _ = kept.formats.remove(&asset);
        let _ = kept.films.remove(&asset);
    });
}

/// Another project is open: no answer is kept.
pub(crate) fn clear() {
    KEPT.with_borrow_mut(|kept| {
        kept.formats.clear();
        kept.films.clear();
        kept.behind = None;
    });
}

/// Whether an answer has begun reading a file since this was last asked: the window then waits for it as for the other
/// files being read (`media_pending`), and finds the answers again once they are all read ([`files_read`]).
pub(crate) fn began_reading() -> bool {
    KEPT.with_borrow_mut(|kept| std::mem::take(&mut kept.began))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests {
    use serde_json::json;

    /// How many pictures [`hd_picture`] makes (a reader takes the rate of a stream of one for its fields').
    const PICTURES: usize = 6;

    /// A few pictures of MPEG-2 video in format `format` (720p: 59.94 progressive frames a second; 1080 and SD: 29.97
    /// interlaced).
    fn hd_picture(format: disccraft_mpeg2venc::encoder::Format) -> Vec<u8> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, FrameRate};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 6,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: true,
            format,
            pulldown: false,
        })
        .unwrap();
        let (width, height) = match format {
            Format::Hd720 => {
                encoder.set_progressive(FrameRate::Fps59_94).unwrap();
                (1280_u16, 720_u16)
            }
            Format::Sd => (720, 480),
            _ => (1920, 1088),
        };
        let samples = usize::from(width) * usize::from(height);
        let frame = disccraft_mpeg2venc::Frame420 {
            width,
            height,
            y: vec![90; samples],
            cb: vec![128; samples / 4],
            cr: vec![128; samples / 4],
        };
        let mut video = Vec::new();
        for _ in 0..PICTURES {
            video.extend(encoder.encode_frame(&frame).unwrap());
        }
        video.extend(encoder.finish());
        video
    }

    /// M6.1415: `pictures` pictures of progressive 720p MPEG-2 video at `rate` (an NTSC DVD makes 23.976 of them film).
    pub(crate) fn progressive_720(
        rate: disccraft_mpeg2venc::encoder::FrameRate,
        pictures: usize,
    ) -> Vec<u8> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 12,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: true,
            format: Format::Hd720,
            pulldown: false,
        })
        .unwrap();
        encoder.set_progressive(rate).unwrap();
        let frame = disccraft_mpeg2venc::Frame420 {
            width: 1280,
            height: 720,
            y: vec![90; 1280 * 720],
            cb: vec![128; 640 * 360],
            cr: vec![128; 640 * 360],
        };
        let mut video = Vec::new();
        for _ in 0..pictures {
            video.extend(encoder.encode_frame(&frame).unwrap());
        }
        video.extend(encoder.finish());
        video
    }

    /// M6.1412: a pass of the window over an HD Blu-ray of 200 timelines asks the system nothing about their files to say
    /// what their titles are, once the files are read: each pass asked it for each title it drew (the Project panel's
    /// rows, the Timeline Viewer, the Monitor, Properties), 816 times a pass here, 29 ms of the processor a pass in a test
    /// build (2 times and 10 ms after). And what it says follows the files: a 720p59.94 video's title counts its own
    /// frames, a 1080i one's 29.97, on a 1080p23.976 disc.
    #[test]
    fn a_pass_asks_no_file_what_its_titles_are() {
        use crate::app::Selection;
        use disccraft_mpeg2venc::encoder::Format;

        let dir = disccraft_test_support::TempDir::new("title-formats").unwrap();
        let pictures = [hd_picture(Format::Hd720), hd_picture(Format::Hd1080)];
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.run("file.new", json!({ "kind": "bluRay" }));
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080p23.976" }));
        let mut timelines = Vec::new();
        for n in 0..200 {
            let file = dir.join(format!("clip{n:03}.m2v"));
            std::fs::write(&file, pictures.get(n % 2).unwrap()).unwrap();
            let project = &mut window.app.session.project;
            let video = project.add_asset(&file).unwrap();
            timelines.push(project.add_timeline(video, None).unwrap());
        }
        let first = *timelines.first().unwrap();
        window.app.select(Selection::Timeline(first));
        // Until the engine reads no file (the window's own flag stays up: the Project panel's picture of the timeline's
        // video is asked for again and again while its file is opened and let go of among the 200).
        let read = |window: &mut crate::ui_test::Window| {
            let pending = window
                .app
                .session
                .execute("asset.pending", &json!({}))
                .unwrap();
            ["pending", "opening"].iter().all(|list| {
                pending
                    .get(*list)
                    .and_then(serde_json::Value::as_array)
                    .is_none_or(Vec::is_empty)
            })
        };
        let began = std::time::Instant::now();
        let _ = window.pass(Vec::new());
        while !read(&mut window) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(window.settle_timeline(first.0));
        // (Asked as the window asks, once the files are read.)
        let rates: Vec<_> = timelines
            .iter()
            .take(2)
            .map(|id| crate::timeline_view::timecode_rate(&window.app.session.project, *id))
            .collect();
        assert_eq!(rates, [(60_000, 1001), (30_000, 1001)]);
        let passes = 20_u32;
        let stats = disccraft_transcode::file_stats();
        let effort = disccraft_test_support::Effort::start();
        for _ in 0..passes {
            // (As in a window whose files are read: the pass does not ask the engine about each of them.)
            window.app.media_pending = false;
            let _ = window.pass(Vec::new());
        }
        let spent = effort.spent();
        let stats = disccraft_transcode::file_stats() - stats;
        eprintln!(
            "M6.1412: {passes} passes, {stats} stats, {:?} of the processor a pass",
            spent / passes
        );
        // (Two a pass are the Project panel's picture's, asked for again while its file is let go of.)
        assert!(
            stats < u64::from(passes) * 10,
            "{stats} questions about the files in {passes} passes"
        );
    }

    /// M6.1412: an answer is kept while what it was found from stays, and found again when the asset's format, the disc's
    /// or the files read change; while it is kept nothing asks the system about the file.
    #[test]
    fn an_answer_is_kept_until_what_it_was_found_from_changes() {
        use disccraft_project::{BdVideo, DiscKind, Project};

        let dir = disccraft_test_support::TempDir::new("title-format-kept").unwrap();
        let file = dir.join("clip.m2v");
        std::fs::write(
            &file,
            hd_picture(disccraft_mpeg2venc::encoder::Format::Hd720),
        )
        .unwrap();
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = BdVideo::Hd1080p23;
        let asset = project.add_asset(&file).unwrap();
        // (Read as the window has it read, on a thread of its own: the first answer is the disc's.)
        let first = super::asset_format(&project, asset);
        assert!(super::began_reading());
        assert_eq!(first, (BdVideo::Hd1080p23, false));
        let read = std::time::Instant::now();
        while !disccraft_transcode::probe_ready(&file) {
            assert!(read.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Kept until the files are read.
        assert_eq!(super::asset_format(&project, asset), first);
        super::files_read();
        assert_eq!(
            super::asset_format(&project, asset),
            (BdVideo::Hd720p59, false)
        );
        assert!(!super::began_reading());
        let stats = disccraft_transcode::file_stats();
        for _ in 0..100 {
            assert_eq!(
                super::asset_format(&project, asset),
                (BdVideo::Hd720p59, false)
            );
        }
        assert_eq!(disccraft_transcode::file_stats(), stats);
        // The asset's own format.
        project.assets.get_mut(&asset).unwrap().bluray_video = Some(BdVideo::Hd1080i59);
        assert_eq!(
            super::asset_format(&project, asset),
            (BdVideo::Hd1080i59, false)
        );
        // An SD Blu-ray keeps it HD in its file's format.
        project.settings.bd_video = BdVideo::Sd;
        assert_eq!(
            super::asset_format(&project, asset),
            (BdVideo::Hd720p59, true)
        );
        // Its file changed: found again (M6.1519: the file looked at once for it).
        let stats = disccraft_transcode::file_stats();
        super::forget(asset);
        assert_eq!(
            super::asset_format(&project, asset),
            (BdVideo::Hd720p59, true)
        );
        assert_eq!(disccraft_transcode::file_stats() - stats, 1, "looked at");
        // A DVD reads nothing for it.
        project.settings.kind = DiscKind::Dvd;
        let stats = disccraft_transcode::file_stats();
        assert_eq!(super::asset_format(&project, asset), (BdVideo::Sd, false));
        assert_eq!(disccraft_transcode::file_stats(), stats);
    }

    /// M6.1414: an SD video's titles on an HD disc are SD, in its own size and rate, while nothing but such video is in
    /// them, and in the disc's format with a clip of another behind it; the window follows its titles' clips.
    #[test]
    fn an_sd_title_of_an_hd_disc_follows_its_clips() {
        use disccraft_mpeg2venc::encoder::Format;
        use disccraft_project::BdVideo;

        let dir = disccraft_test_support::TempDir::new("title-format-sd").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        let _ = window.run("file.new", json!({ "kind": "bluRay" }));
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080i59.94" }));
        let assets = [
            ("sd.m2v", Format::Sd),
            ("sd2.m2v", Format::Sd),
            ("hd.m2v", Format::Hd720),
        ]
        .map(|(name, format)| {
            let file = dir.join(name);
            std::fs::write(&file, hd_picture(format)).unwrap();
            window.app.session.project.add_asset(&file).unwrap()
        });
        let [sd, more_sd, hd] = assets;
        let title = window.app.session.project.add_timeline(sd, None).unwrap();
        let format = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            super::title_bd_video(project, project.timeline(title).unwrap())
        };
        let frame = |window: &crate::ui_test::Window| {
            crate::project_panel::title_frame(&window.app.session.project, title)
        };
        // Read as the window has them read: until then, the disc's format.
        assert_eq!(format(&window), BdVideo::Hd1080i59);
        for asset in &assets {
            let project = &window.app.session.project;
            let file = project.assets.get(asset).unwrap().media_file().into_owned();
            disccraft_transcode::warm(&file);
            let read = std::time::Instant::now();
            while !disccraft_transcode::probe_ready(&file) {
                assert!(read.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        super::files_read();
        assert_eq!(format(&window), BdVideo::Sd480i);
        assert_eq!(frame(&window), ((720, 480), (30_000, 1001)));
        // (A command's edits, each followed at once.)
        let add = |window: &mut crate::ui_test::Window, video: disccraft_project::AssetId| {
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": title.0, "asset": video.0 }),
            );
        };
        add(&mut window, more_sd);
        assert_eq!(format(&window), BdVideo::Sd480i);
        add(&mut window, hd);
        assert_eq!(format(&window), BdVideo::Hd1080i59);
        assert_eq!(frame(&window), ((1920, 1080), (30_000, 1001)));
        // The build says the same.
        let project = &window.app.session.project;
        let timeline = project.timeline(title).unwrap();
        assert_eq!(
            disccraft_build::title_bd_video(project, timeline),
            BdVideo::Hd1080i59
        );
        let _ = window.run("edit.undo", json!({}));
        assert_eq!(format(&window), BdVideo::Sd480i);
        // Its timecodes count its own frames, not the 23.976 of a 1080p disc, in the window as in the build.
        let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080p23.976" }));
        let project = &window.app.session.project;
        let rate = super::timecode_rate_of(project, title);
        assert_eq!(rate, disccraft_project::FrameRate::FPS_29_97);
        assert_eq!(rate, disccraft_build::timecode_rate_of(project, title));
    }

    /// M6.1415: the window's rate of a DVD timeline's timecodes is its first video clip's, as the commands have it
    /// (`disccraft_build::timeline_timecode_rate`), found without reading its file: the disc's while it is read on a
    /// thread of its own, then 23.976 for film on NTSC; and found again at once when its preset or its frame blending
    /// change, or the disc's TV standard. While it is kept nothing asks the system about the file.
    #[test]
    fn a_dvd_timelines_rate_is_its_first_clips_without_waiting() {
        use disccraft_mpeg2venc::encoder::FrameRate as Rate;
        use disccraft_project::{FrameRate, Project};

        let dir = disccraft_test_support::TempDir::new("title-format-dvd-rate").unwrap();
        let file = dir.join("film.m2v");
        std::fs::write(&file, progressive_720(Rate::Fps23_976, PICTURES)).unwrap();
        let mut project = Project::default();
        let asset = project.add_asset(&file).unwrap();
        let id = project.add_timeline(asset, None).unwrap();
        let rate = |project: &Project| super::timecode_rate_of(project, id);
        let ntsc = FrameRate::FPS_29_97;
        // While it is still to be found, the disc's.
        assert_eq!(rate(&project), ntsc);
        assert!(super::began_reading());
        let began = std::time::Instant::now();
        while disccraft_transcode::warming(&file) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(rate(&project), ntsc);
        super::files_read();
        assert_eq!(rate(&project), FrameRate::FPS_23_976);
        assert_eq!(
            rate(&project),
            disccraft_build::timecode_rate_of(&project, id)
        );
        let stats = disccraft_transcode::file_stats();
        for _ in 0..100 {
            assert_eq!(rate(&project), FrameRate::FPS_23_976);
        }
        assert_eq!(disccraft_transcode::file_stats(), stats);
        // A 29.97 preset of its own, a film one, then Automatic with its frames blended.
        let found = project.assets.get_mut(&asset).unwrap();
        found.transcode_kbps = Some(7000);
        assert_eq!(rate(&project), ntsc);
        project.assets.get_mut(&asset).unwrap().transcode_film = true;
        assert_eq!(rate(&project), FrameRate::FPS_23_976);
        let found = project.assets.get_mut(&asset).unwrap();
        found.transcode_kbps = None;
        found.frame_blend = true;
        assert_eq!(rate(&project), ntsc);
        assert_eq!(
            rate(&project),
            disccraft_build::timecode_rate_of(&project, id)
        );
        // PAL.
        project.settings.standard = disccraft_project::VideoStandard::Pal;
        assert_eq!(rate(&project), FrameRate::new(25, 1));
    }
}
