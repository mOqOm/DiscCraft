//! M6.1694: what a disc's image takes besides what the estimate counts of its titles, menus, subtitles and ROM content:
//! its file system (UDF, on a DVD with its ISO 9660 bridge) and its navigation files (a DVD's `.IFO` and `.BUP` files, a
//! Blu-ray's index, movie objects, playlists, clip information and certificate files). The estimate did not count it, and
//! the rates left 0.2 % of the disc for it: a DVD's image came out 0.62 to 0.98 MB larger than its streams (1 to 10 titles),
//! a Blu-ray's 1.40 to 2.26 MB (1 to 31 clips). That is inside the 0.2 % of a disc of a real size, but a disc of a few MB
//! whose estimate said it fitted came out larger than it (`discTooLarge`). It is counted here as at most it takes, from the
//! layout DiscCraft writes (`disccraft_udf`): a DVD's 261 sectors before its partition, a sector for each file's entry, its
//! video's identifiers, 16 unused sectors before each `.BUP` and a sector for its anchor at the end; a Blu-ray's 512 sectors
//! before its partition, its metadata (the entries of its folders and files and their identifiers, in whole units of 32
//! blocks) and the metadata's mirror. The navigation files by what they hold at most: a DVD's `VIDEO_TS.IFO` 8 KiB, a KiB a
//! title, 4 KiB a menu and 64 bytes a button; a title set's `.IFO` 16 KiB, 12 bytes a second (its VOBU address map and time
//! map) and 256 bytes a chapter and a clip (measured: 6 and 14 KiB `VIDEO_TS.IFO` for a title and for three with a menu, 12,
//! 45 and 70 KiB a title set's for 10 seconds, 75 and 136 minutes); a Blu-ray's clip information 600 bytes and 16 a
//! second (measured 352 to 992 bytes, 11.3 a second for 2 hours), each playlist a sector and 16 bytes a chapter and 128 an
//! item, its index and movie objects 128 bytes a title or a menu. The ROM content's own entries are counted with it
//! (`disccraft_project::rom_disc_bytes`); a Blu-ray's are in its metadata's units here.

use std::cell::Cell;
use std::marker::PhantomData;
use std::path::Path;

use disccraft_project::{Capacity, DiscKind, Project};

use super::{DvdError, slideshow_seconds, timeline_play_seconds};

/// A disc's sector, bytes.
const SECTOR: u64 = 2048;
/// The most of a VOB file (`disccraft_psmux`'s `VOB_FILE_MAX_SECTORS`), bytes.
const VOB_FILE_BYTES: u64 = 524_287 * SECTOR;
/// The most a DVD's title takes a second, bytes: the program stream's 10.08 Mbit/s (a VOB file more than it takes only
/// adds a file's entry).
const DVD_MOST_A_SECOND: f64 = 10_080_000.0 / 8.0;
/// What a file identifier takes in a folder, bytes, at most (38 and a name of 13 characters, in whole words), and its
/// folder's own (the parent's).
const IDENTIFIER: u64 = 52;
const PARENT_IDENTIFIER: u64 = 40;

thread_local! {
    /// How many [`UncountedFileSystem`]s this thread holds.
    static UNCOUNTED: Cell<u32> = const { Cell::new(0) };
}

/// For the tests of a disc that comes out larger than its estimate (`disc_fit` in `disccraft-build`'s tests) and nothing
/// else: while one is held, the estimates and the rates worked out on this thread count the disc's file system and its
/// navigation files as before M6.1694 (for nothing: the rates leave them 0.2 % of the disc), so that the titles of a disc of
/// a few MB take all of it and the disc comes out larger than its capacity. Let go, they are counted again. DiscCraft
/// itself never holds one (a test of this module looks: only tests name it).
#[doc(hidden)]
#[must_use]
pub struct UncountedFileSystem(PhantomData<*const ()>);

impl UncountedFileSystem {
    /// Starts counting the file system for nothing on this thread.
    pub fn for_tests() -> Self {
        UNCOUNTED.with(|held| held.set(held.get().saturating_add(1)));
        Self(PhantomData)
    }
}

impl Drop for UncountedFileSystem {
    fn drop(&mut self) {
        UNCOUNTED.with(|held| held.set(held.get().saturating_sub(1)));
    }
}

/// The bytes of the file system and the navigation files of `project`'s disc, at most ([module](self)); none while this
/// thread holds an [`UncountedFileSystem`].
pub(super) fn image_bytes(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> u64 {
    if UNCOUNTED.with(Cell::get) > 0 {
        return 0;
    }
    let titles = Titles::of(project, probe);
    let sectors = match project.settings.kind {
        DiscKind::Dvd => dvd_sectors(project, &titles),
        DiscKind::BluRay => bd_sectors(project, &titles),
    };
    sectors.saturating_mul(SECTOR)
}

/// What the titles of a project are, as their navigation counts them.
struct Titles {
    /// How long each title (timeline and slideshow) plays, seconds (0 for one whose files cannot be read).
    seconds: Vec<f64>,
    /// Their chapters and clips.
    chapters: u64,
    /// The playlists and chapter playlists, and the items of the playlists.
    playlists: u64,
    playlist_items: u64,
    /// The menus and their buttons.
    menus: u64,
    buttons: u64,
}

impl Titles {
    fn of(project: &Project, probe: &dyn Fn(&Path) -> Result<f64, DvdError>) -> Self {
        let timelines = project
            .timelines
            .values()
            .map(|timeline| timeline_play_seconds(project, timeline, probe).unwrap_or(0.0));
        let slideshows = (project.slideshows.values())
            .map(|slideshow| slideshow_seconds(project, slideshow).unwrap_or(0.0));
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let chapters = project.timelines.values().fold(0_u64, |sum, timeline| {
            sum.saturating_add(count(timeline.chapters.len()))
                .saturating_add(count(timeline.videos().len()))
        });
        let slides = project.slideshows.values().fold(0_u64, |sum, slideshow| {
            sum.saturating_add(count(slideshow.slides.len()))
        });
        let playlist_items = project.playlists.values().fold(0_u64, |sum, playlist| {
            sum.saturating_add(count(playlist.items.len()))
        });
        let buttons = project.menus.values().fold(0_u64, |sum, menu| {
            sum.saturating_add(count(menu.buttons.len()))
        });
        Self {
            seconds: timelines.chain(slideshows).collect(),
            chapters: chapters.saturating_add(slides),
            playlists: count(project.playlists.len())
                .saturating_add(count(project.chapter_playlists.len())),
            playlist_items,
            menus: count(project.menus.len()),
            buttons,
        }
    }

    fn titles(&self) -> u64 {
        u64::try_from(self.seconds.len()).unwrap_or(u64::MAX)
    }
}

/// The whole sectors of `bytes`.
fn sectors(bytes: f64) -> u64 {
    // `as` saturates; bytes of a disc's navigation.
    (bytes.max(0.0).ceil() as u64).div_ceil(SECTOR)
}

/// The blocks of the identifiers of a folder of `entries`.
fn identifier_blocks(entries: u64) -> u64 {
    entries
        .saturating_mul(IDENTIFIER)
        .saturating_add(PARENT_IDENTIFIER)
        .div_ceil(SECTOR)
        .max(1)
}

/// A DVD's ([module](self)): one title set a title (Encore's and DiscCraft's menus of the other aspect ratio may add one
/// with an empty title), a VOB file for each GiB of a title at the program stream's rate.
fn dvd_sectors(project: &Project, titles: &Titles) -> u64 {
    let menus = u64::from(titles.menus > 0);
    let sets = titles.titles().saturating_add(menus);
    let vobs = titles.seconds.iter().fold(menus, |sum, seconds| {
        // `as` saturates; bytes of a title.
        let bytes = (seconds.max(0.0) * DVD_MOST_A_SECOND) as u64;
        sum.saturating_add(bytes.div_ceil(VOB_FILE_BYTES).max(1))
    });
    // VIDEO_TS.IFO and .BUP and VOB, and each title set's .IFO, .BUP and menu VOB, and its VOBs.
    let files = sets
        .saturating_mul(2 + menus)
        .saturating_add(2 + menus)
        .saturating_add(vobs);
    let video_manager = sectors(
        8192.0
            + 1024.0 * (titles.titles() + titles.playlists + menus) as f64
            + 4096.0 * titles.menus as f64
            + 64.0 * titles.buttons as f64,
    );
    let per_chapter = 256.0 * titles.chapters as f64;
    let title_sets = titles
        .seconds
        .iter()
        .map(|seconds| sectors(16_384.0 + 12.0 * seconds.max(0.0)))
        .chain((menus > 0).then(|| sectors(16_384.0)))
        .fold(0_u64, u64::saturating_add)
        .saturating_add(sectors(per_chapter + 2048.0 * titles.playlists as f64));
    let layer_break = if project.settings.capacity == Capacity::Dvd9 {
        16
    } else {
        0
    };
    // Before the partition; its descriptors, the root's and VIDEO_TS's entries and the root's identifiers; the anchor.
    [
        5,
        identifier_blocks(files),
        files,
        sets.saturating_add(1).saturating_mul(16),
        video_manager.saturating_add(title_sets).saturating_mul(2),
        1,
        layer_break,
    ]
    .into_iter()
    .fold(261, u64::saturating_add)
}

/// A Blu-ray's ([module](self)): a clip for each title and menu (and one more), with its playlist, clip information and
/// stream and the copies of the first two, and each playlist and chapter playlist with its copy.
fn bd_sectors(project: &Project, titles: &Titles) -> u64 {
    let clips = titles
        .titles()
        .saturating_add(titles.menus)
        .saturating_add(1);
    let playlists = clips.saturating_add(titles.playlists);
    // index.bdmv, MovieObject.bdmv and CERTIFICATE's id.bdmv, each with its copy.
    let files = clips
        .saturating_mul(5)
        .saturating_add(titles.playlists.saturating_mul(2))
        .saturating_add(6);
    // Ten folders of a few entries, the playlists' two and the clip information's and the streams' three.
    let folders = [
        20,
        identifier_blocks(playlists)
            .saturating_add(1)
            .saturating_mul(2),
        identifier_blocks(clips).saturating_add(1).saturating_mul(3),
    ]
    .into_iter()
    .fold(0, u64::saturating_add);
    let rom = project
        .rom_content()
        .map(|content| {
            let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
            count(content.files.len())
                .saturating_add(count(content.folders.len()).saturating_mul(2))
        })
        .unwrap_or(0);
    let metadata = [2, folders, files, rom]
        .into_iter()
        .fold(0, u64::saturating_add)
        .checked_next_multiple_of(32)
        .unwrap_or(u64::MAX)
        .saturating_sub(rom);
    let objects = (titles.titles() + titles.menus + titles.playlists) as f64;
    let clip_information = titles
        .seconds
        .iter()
        .map(|seconds| sectors(600.0 + 16.0 * seconds.max(0.0)))
        .fold(clips.saturating_sub(titles.titles()), u64::saturating_add);
    let navigation = [
        sectors(128.0 + 16.0 * objects),
        sectors(128.0 + 128.0 * objects),
        1,
        clip_information,
        playlists,
        sectors(16.0 * titles.chapters as f64 + 128.0 * titles.playlist_items as f64),
    ]
    .into_iter()
    .fold(0, u64::saturating_add);
    // Before the partition, its descriptors, the metadata and its mirror, the navigation files and their copies, the
    // anchor.
    [
        32,
        metadata.saturating_mul(2),
        navigation.saturating_mul(2),
        1,
    ]
    .into_iter()
    .fold(512, u64::saturating_add)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::Path;

    use disccraft_project::{BdVideo, Capacity, DiscKind, Link, Project};

    use super::image_bytes;

    /// A project of `titles` titles of a clip of `seconds` on a disc of `kind`, with `menus` menus of a button for each
    /// title (at most 36).
    fn project(
        kind: DiscKind,
        (titles, seconds): (usize, f64),
        menus: usize,
    ) -> Result<(Project, f64), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = BdVideo::Hd720p59;
        let clip = project.add_asset(Path::new("clip.mp4"))?;
        let mut timelines = Vec::new();
        for _ in 0..titles {
            timelines.push(project.add_timeline(clip, None)?);
        }
        for _ in 0..menus {
            let menu = project.add_menu(None)?;
            for (n, timeline) in timelines.iter().enumerate().take(36) {
                let link = Link::Timeline {
                    id: *timeline,
                    chapter: 0,
                };
                project.add_button(menu, format!("Title {n}"), None, link)?;
            }
        }
        Ok((project, seconds))
    }

    fn bytes(project: &Project, seconds: f64) -> u64 {
        image_bytes(project, &|_: &Path| Ok(seconds))
    }

    /// M6.1694: no less than DiscCraft's images of such discs took besides their streams (an image less the bytes of its
    /// VOB or m2ts files, the menus' aside), and not much more.
    #[test]
    fn what_a_discs_file_system_and_navigation_take_is_counted() -> Result<(), Box<dyn Error>> {
        for (kind, titles, seconds, menus, measured) in [
            // A DVD of a title of 10 seconds, of three with a menu, of one of 75 minutes; a Blu-ray of a title of 10
            // seconds, of 30 with a menu, of one of 2 hours 6 minutes.
            (DiscKind::Dvd, 1, 10.0, 0, 661_504),
            (DiscKind::Dvd, 3, 10.0, 1, 819_200),
            (DiscKind::Dvd, 1, 4_500.0, 0, 735_232),
            (DiscKind::BluRay, 1, 10.0, 0, 1_398_784),
            (DiscKind::BluRay, 30, 10.0, 1, 2_299_904),
            (DiscKind::BluRay, 1, 7_560.0, 0, 1_558_528),
        ] {
            let (project, seconds) = project(kind, (titles, seconds), menus)?;
            let counted = bytes(&project, seconds);
            let case =
                format!("{kind:?} of {titles} titles of {seconds} s, {menus} menus: {counted}");
            assert!(counted >= measured, "{case}, measured {measured}");
            assert!(counted < measured + 300_000, "{case}, measured {measured}");
        }
        Ok(())
    }

    /// M6.1694: while a thread holds an [`UncountedFileSystem`](super::UncountedFileSystem), the file system is counted for
    /// nothing on it, and again once it is let go; not on other threads.
    #[test]
    fn the_file_system_is_counted_for_nothing_only_while_the_guard_is_held()
    -> Result<(), Box<dyn Error>> {
        let (project, seconds) = project(DiscKind::BluRay, (1, 10.0), 0)?;
        let counted = bytes(&project, seconds);
        assert!(counted > 1_000_000, "{counted}");
        {
            let _outer = super::UncountedFileSystem::for_tests();
            assert_eq!(bytes(&project, seconds), 0);
            {
                let _inner = super::UncountedFileSystem::for_tests();
                assert_eq!(bytes(&project, seconds), 0);
            }
            assert_eq!(bytes(&project, seconds), 0);
            let other = std::thread::scope(|scope| scope.spawn(|| bytes(&project, seconds)).join());
            assert_eq!(other.ok(), Some(counted));
        }
        assert_eq!(bytes(&project, seconds), counted);
        Ok(())
    }

    /// M6.1694: nothing in DiscCraft holds an [`UncountedFileSystem`](super::UncountedFileSystem): of the sources of the
    /// workspace's crates and programs (their `src` folders; their `tests` may), only this module and the lines that hand it
    /// on name it.
    #[test]
    fn nothing_but_tests_counts_the_file_system_for_nothing() -> Result<(), Box<dyn Error>> {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut sources = Vec::new();
        for group in ["crates", "apps"] {
            for member in std::fs::read_dir(workspace.join(group))? {
                sources.push(member?.path().join("src"));
            }
        }
        sources.push(workspace.join("xtask/src"));
        let this = Path::new(file!()).file_name();
        let mut named = Vec::new();
        while let Some(path) = sources.pop() {
            if path.is_dir() {
                for entry in std::fs::read_dir(&path)? {
                    sources.push(entry?.path());
                }
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs")
                || path.file_name() == this
            {
                continue;
            }
            let text = std::fs::read_to_string(&path)?;
            for line in text
                .lines()
                .filter(|line| line.contains("UncountedFileSystem"))
            {
                let handed_on = line.trim_start().starts_with("pub use ");
                if !handed_on {
                    named.push(format!("{}: {line}", path.display()));
                }
            }
        }
        assert!(named.is_empty(), "{named:#?}");
        Ok(())
    }

    /// M6.1694: what they take is less than the 0.2 % of a disc of a real size that the rates leave them, for a disc with
    /// many titles and menus too: the rates of such discs are as before.
    #[test]
    fn a_disc_of_a_real_size_leaves_its_share_for_them() -> Result<(), Box<dyn Error>> {
        for (kind, capacity, titles, seconds, menus) in [
            (DiscKind::Dvd, Capacity::Dvd5, 99, 160.0, 30),
            (DiscKind::Dvd, Capacity::Dvd5, 1, 16.0 * 3600.0, 1),
            (DiscKind::Dvd, Capacity::Dvd9, 99, 300.0, 99),
            (DiscKind::BluRay, Capacity::Bd25, 999, 30.0, 100),
            (DiscKind::BluRay, Capacity::Bd25, 1, 24.0 * 3600.0, 1),
            (DiscKind::BluRay, Capacity::Bd50, 999, 60.0, 200),
        ] {
            let (mut project, seconds) = project(kind, (titles, seconds), menus)?;
            project.settings.capacity = capacity;
            let counted = bytes(&project, seconds);
            assert!(
                counted < capacity.bytes() / 500,
                "{kind:?} of {titles} titles, {menus} menus: {counted}"
            );
        }
        Ok(())
    }
}
