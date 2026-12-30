//! What a build writes, and whether the drives it writes to have room for it: asked by the window (M6.1064) and the
//! command line (M6.1066) before a build begins. A Blu-ray takes hours, and one that ran out of room told so at the end.

use crate::{BD_ROOT_NAMES, DVD_ROOT_NAMES, image_folder, image_part, work_folder};
use crate::{BuildOptions, OutputKind, TranscodeStatus, ready_cache, transcode_status};
use disccraft_project::{AssetId, DiscKind, Project, TimelineId};
use std::path::{Path, PathBuf};

/// A drive that has too little room for a build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomShort {
    /// The folder written to.
    pub folder: PathBuf,
    /// What is written there, about, in bytes.
    pub needed: u64,
    /// What can be written there, in bytes.
    pub free: u64,
}

/// The first of `writes` (a folder and the bytes written there) whose drive has too little room. What goes to one drive is
/// counted together; `free` tells a folder's room.
pub fn short_of_room(
    writes: &[(PathBuf, u64)],
    same_drive: impl Fn(&Path, &Path) -> bool,
    free: impl Fn(&Path) -> Option<u64>,
) -> Option<RoomShort> {
    writes.iter().find_map(|(folder, _)| {
        let needed = writes
            .iter()
            .filter(|(other, _)| other == folder || same_drive(other, folder))
            .fold(0_u64, |sum, (_, bytes)| sum.saturating_add(*bytes));
        let free = free(folder)?;
        (free < needed).then(|| RoomShort {
            folder: folder.clone(),
            needed,
            free,
        })
    })
}

/// How large a build's parts come out.
pub struct Sizes<'a> {
    /// The disc.
    pub disc: u64,
    /// The menus, of the disc (M6.1214: a DVD's are in its folder until they are in its image).
    pub menus: u64,
    /// Each timeline's titles, about.
    pub timeline: &'a dyn Fn(TimelineId) -> u64,
    /// Whether a video is converted by the build (its conversion is not in the cache yet).
    pub made_anew: &'a dyn Fn(AssetId) -> bool,
    /// M6.1478: what the build takes out into the cache of the videos that go on the disc as they are, and that is not
    /// there yet ([`taken_out`]); M6.1483: and the sound it converts or joins there; M6.1530: and the rest it makes there
    /// but the titles a Blu-ray encodes itself.
    pub taken_out: u64,
}

/// M6.1478: what the build of `project` with `options` takes out into its cache of the videos that go on the disc as they
/// are, and that is not there yet (`disccraft_dvd::taken_out_bytes`; not of what it leaves off the disc); M6.1483: and
/// the sound it converts or joins there (`disccraft_dvd::sound_made_bytes`: a Blu-ray's too). M6.1530: and what it makes
/// there of sound that goes on the disc as it is, the videos a DVD (or an SD Blu-ray) converts, each whole and once, and
/// joins for its titles, and the moving menus that are not rendered yet: all of it but the titles a Blu-ray encodes
/// itself, which [`writes_of`] counts by the timelines'. It reads the files' first bytes and indexes: the window has it
/// worked out off its own thread, with the transcode status.
#[must_use]
pub fn taken_out(project: &Project, options: &BuildOptions) -> u64 {
    made_in(project, options, &crate::cache_dir(options))
}

/// [`taken_out`] into `cache`, of `project` as the build makes it (without what it leaves off the disc).
fn made_in(project: &Project, options: &BuildOptions, cache: &Path) -> u64 {
    let Ok((disc, _)) = crate::for_build(project) else {
        return 0;
    };
    // (M6.1636: and a Blu-ray's parental versions, [`crate::as_rated`].)
    let disc = crate::with_parental(disc);
    let rendered = |menu| crate::rendered_motion_menu(project, options, menu).is_some();
    [
        disccraft_dvd::taken_out_bytes(&disc, cache),
        disccraft_dvd::sound_made_bytes(&disc, cache),
        disccraft_dvd::converted_video_bytes(&disc, cache),
        disccraft_dvd::joined_video_bytes(&disc, cache),
        // (M6.1647: and the black videos it makes there.)
        disccraft_dvd::black_made_bytes(&disc, cache),
        disccraft_dvd::motion_menus_made_bytes(&disc, &rendered),
    ]
    .into_iter()
    .fold(0_u64, u64::saturating_add)
}

/// What a build with `options` writes, with the places: the disc ([`room_needed`]), and the conversions it has yet to make
/// to `cache` (M6.1478: and what it takes out there of the files that go on the disc as they are; M6.1483: and the sound
/// it converts or joins there). M6.1530: the titles a Blu-ray encodes itself are counted as large as their timelines', but
/// for the clips that an earlier timeline has (its file and its trim: the build encodes them once); the rest is
/// `sizes.taken_out`.
/// M6.1636: the titles of `project` as its build makes them ([`crate::as_rated`]): the window's counted the hidden ones
/// (a button's transition, a Blu-ray's parental versions) for none, though `sizes` are of them. M6.1639: and of each title a
/// Blu-ray encodes, the groups of pictures it encodes again around each of its chapters ([`chapter_groups`]).
#[must_use]
pub fn writes_of(
    project: &Project,
    options: &BuildOptions,
    cache: &Path,
    sizes: &Sizes<'_>,
) -> Vec<(PathBuf, u64)> {
    writes_as_built(&crate::as_rated(project), options, cache, sizes)
}

/// [`writes_of`] `project` as its build makes it.
fn writes_as_built(
    project: &Project,
    options: &BuildOptions,
    cache: &Path,
    sizes: &Sizes<'_>,
) -> Vec<(PathBuf, u64)> {
    let mut encoded = std::collections::BTreeSet::new();
    let mut transcodes = 0_u64;
    // (The budget of the titles, for the seconds each encodes and the rates of their black: worked out once, when it is
    // asked for.)
    let mut known = None;
    let mut budget = || {
        known
            .get_or_insert_with(|| disccraft_dvd::hd_budget(project).ok().flatten())
            .clone()
    };
    for (id, timeline) in &project.timelines {
        if !disccraft_dvd::encodes_title(project, timeline) {
            continue;
        }
        let clips = timeline.videos().into_iter().enumerate();
        let anew = clips
            .filter(|(_, asset)| (sizes.made_anew)(*asset))
            .map(|(index, asset)| {
                let trim = timeline.video_trim(index);
                (asset, trim.start, trim.end)
            });
        let anew: Vec<_> = anew.filter(|clip| !encoded.contains(clip)).collect();
        if !anew.is_empty() {
            encoded.extend(anew);
            let bytes = (sizes.timeline)(*id);
            let seconds = budget().and_then(|budget| encoded_seconds(&budget, *id));
            let again = chapter_groups(timeline, bytes, seconds);
            transcodes = transcodes.saturating_add(bytes).saturating_add(again);
        } else if let Some(budget) = budget() {
            // M6.1650: the black it encodes that the last build did not (a timeline of sound alone's, the black after the
            // video or in a gap of a title whose clips were made before): it was counted for nothing.
            let black = disccraft_dvd::hd_black_made_bytes(project, timeline, cache, &budget);
            transcodes = transcodes.saturating_add(black);
        }
    }
    vec![
        (
            options.path.clone(),
            room_needed(project.settings.kind, options, (sizes.disc, sizes.menus)),
        ),
        (
            cache.to_path_buf(),
            transcodes.saturating_add(sizes.taken_out),
        ),
    ]
}

/// How many seconds of video the title of `id` that a Blu-ray encodes has, as `budget` has it (`disccraft_dvd::hd_budget`).
fn encoded_seconds(budget: &disccraft_dvd::HdBudget, id: TimelineId) -> Option<f64> {
    let mut timelines = budget.timelines.iter();
    timelines
        .find(|(of, ..)| *of == id)
        .map(|(_, seconds, _, _)| *seconds)
}

/// The most seconds of a title's video, at its rate, that its build encodes again around one of its chapters
/// (`disccraft_bd`'s chapter groups, M6.877): from the start of a group of pictures at least a quarter of a second before
/// the chapter to the start of one at least a quarter of a second after it, less than two and a half seconds of groups of a
/// second at most (the encoders' longest unless an asset asks for longer), in a tenth more than they took at most.
const AROUND_A_CHAPTER: f64 = 2.75;

/// M6.1639: what the build of a title of `timeline` that a Blu-ray encodes (`bytes` of it, of `seconds` of video) writes
/// into its cache of the groups of pictures it encodes again around each of its chapters (but the first), so that a chapter
/// starts with one: [`AROUND_A_CHAPTER`] of its video at its rate for each, at most all of it. The room a build asks for
/// counted none: of a 10-second title in HD with a chapter in it, 1.6 MB at 11.5 Mbit/s and 3.3 at 25 (1.1 to 1.2 seconds).
fn chapter_groups(timeline: &disccraft_project::Timeline, bytes: u64, seconds: Option<f64>) -> u64 {
    let Some(seconds) = seconds.filter(|seconds| *seconds > 0.0) else {
        return 0;
    };
    let inside = timeline
        .chapters
        .iter()
        .filter(|chapter| chapter.time.0 > 0);
    // `as`: a title has a few hundred chapters at most.
    let again = (inside.count() as f64 * AROUND_A_CHAPTER).min(seconds);
    // `as` saturates; a title's bytes are far inside the range.
    (bytes as f64 * again / seconds).round() as u64
}

/// [`writes_of`] the build of `project` with `options` that begins now, its sizes worked out here; nothing when they
/// cannot be told (the build says what is wrong with the project).
#[must_use]
pub fn build_writes(project: &Project, options: &BuildOptions) -> Vec<(PathBuf, u64)> {
    // M6.1143: what is left off the disc is not written; M6.1636: and what the build adds is, its titles at its rates
    // ([`crate::as_rated`]): the room asked for was that of the project's titles alone.
    let rated = crate::as_rated(project);
    let Ok(estimate) = disccraft_dvd::estimate(&rated) else {
        return Vec::new();
    };
    let cache = ready_cache(options);
    let status = transcode_status(project, Some(&cache));
    let sizes = Sizes {
        disc: estimate.estimated_bytes,
        menus: estimate.menu_bytes,
        timeline: &|id| {
            let mut found = estimate.timelines.iter().filter(|(of, _)| *of == id);
            found.next().map_or(0, |(_, bytes)| *bytes)
        },
        made_anew: &|asset| status.get(&asset) == Some(&TranscodeStatus::Untranscoded),
        taken_out: made_in(project, options, &cache),
    };
    writes_as_built(&rated, options, &cache, &sizes)
}

/// The most bytes of the disc folder and of the image of a disc of `kind` that are on the drive at once while the image is
/// written, for a disc of `disc` bytes whose menus take `menus` of them; and of the folder before. A Blu-ray's clips that
/// are not written straight into its image (M6.1052) are in both for a moment, one at a time. M6.1214: a DVD's titles'
/// VOBs are only in its image, and so its folder has its menus (VIDEO_TS.VOB) and the IFOs, which are taken out of it as
/// they are in the image: the menus are on the drive twice while the image has little else.
fn image_room(kind: DiscKind, (disc, menus): (u64, u64)) -> (u64, u64) {
    match kind {
        DiscKind::Dvd => (disc.max(menus.saturating_mul(2)), menus),
        DiscKind::BluRay => (disc.saturating_add(clip_in_both().min(disc)), disc),
    }
}

/// The largest clip of a Blu-ray's folder that is in its image too for a moment: one that is not written straight into it
/// (M6.1052).
const fn clip_in_both() -> u64 {
    crate::LEAST_APART
}

/// How many bytes the output of a build of a disc of `kind` with `options` needs where it is written, for one of `disc`
/// bytes whose menus take `menus` of them (its transcodes not counted). M6.1083: the image that is there stays until the
/// new one is whole (a DDP image goes once the folder of the new one is made), so it makes no room; only what a build that
/// ended with the program left beside it does. A disc folder takes the place of the one before, not of the transcodes that
/// are kept in it.
fn room_needed(kind: DiscKind, options: &BuildOptions, (disc, menus): (u64, u64)) -> u64 {
    let (image, folder) = image_room(kind, (disc, menus));
    let of_disc = |folder: &Path| {
        let names = DVD_ROOT_NAMES.iter().chain(&BD_ROOT_NAMES);
        names.fold(0_u64, |sum, name| {
            sum.saturating_add(bytes_at(&folder.join(name)))
        })
    };
    let path = &options.path;
    match options.output {
        OutputKind::Folder => disc.saturating_sub(of_disc(path)),
        OutputKind::Iso => {
            let left = of_disc(&image_folder(path)).saturating_add(bytes_at(&image_part(path)));
            image.saturating_sub(left)
        }
        OutputKind::Ddp => {
            let there = image.saturating_sub(bytes_at(path)).max(folder);
            there.saturating_sub(of_disc(&work_folder(path)))
        }
    }
}

/// How large the file or folder `path` is (the files in the folders of it too, at most some thousands).
fn bytes_at(path: &Path) -> u64 {
    let mut total = 0_u64;
    let mut waiting = vec![path.to_path_buf()];
    let mut left = 5_000_u32;
    while let Some(path) = waiting.pop() {
        let Ok(found) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if found.is_dir() {
            let entries = std::fs::read_dir(&path).into_iter().flatten().flatten();
            waiting.extend(entries.map(|entry| entry.path()));
        } else {
            total = total.saturating_add(found.len());
        }
        left = left.saturating_sub(1);
        if left == 0 {
            break;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::{RoomShort, build_writes, room_needed, short_of_room};
    use crate::{BuildOptions, OutputKind};
    use disccraft_project::{DiscKind, Project};
    use std::path::{Path, PathBuf};

    #[test]
    fn what_goes_to_one_drive_is_counted_together() {
        let same = |one: &Path, other: &Path| one.parent() == other.parent();
        let free = |folder: &Path| Some(if folder.starts_with("big") { 100 } else { 30 });
        let writes =
            |one: &str, other: &str| [(PathBuf::from(one), 20_u64), (PathBuf::from(other), 20)];
        assert_eq!(short_of_room(&writes("big/a", "big/b"), same, free), None);
        assert_eq!(short_of_room(&writes("big/a", "small/b"), same, free), None);
        let short = short_of_room(&writes("small/a", "small/b"), same, free);
        assert_eq!(
            short,
            Some(RoomShort {
                folder: PathBuf::from("small/a"),
                needed: 40,
                free: 30
            })
        );
        // A drive that does not tell holds nothing up.
        assert_eq!(
            short_of_room(&writes("small/a", "small/b"), same, |_| None),
            None
        );
    }

    /// M6.1066: the disc's size without what is in its place already, and the cache the build uses.
    #[test]
    fn what_a_build_writes_is_told_before_it() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("build-writes")?;
        let rom = dir.join("rom");
        std::fs::create_dir_all(&rom)?;
        std::fs::write(rom.join("notes.bin"), vec![1_u8; 300_000])?;
        let mut project = Project::default();
        project.settings.rom_content = Some(rom.to_string_lossy().into_owned());
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join("disc"),
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        };
        let writes = build_writes(&project, &options);
        let disc = writes.first().map_or(0, |(_, bytes)| *bytes);
        assert!((300_000..1_000_000).contains(&disc), "{writes:?}");
        let [(target, _), (cache, transcodes)] = writes.as_slice() else {
            return Err(format!("{writes:?}").into());
        };
        assert_eq!((target, cache), (&dir.join("disc"), &dir.join("cache")));
        assert_eq!(*transcodes, 0, "nothing to convert");
        // Built there before: what it takes is given back first.
        std::fs::create_dir_all(dir.join("disc").join("VIDEO_TS"))?;
        std::fs::write(
            dir.join("disc").join("VIDEO_TS").join("A.VOB"),
            vec![0; 200_000],
        )?;
        let again = build_writes(&project, &options);
        assert_eq!(again.first().map(|(_, bytes)| *bytes), Some(disc - 200_000));
        Ok(())
    }

    /// M6.1083: the image that is there stays until the new one is whole, so a build in its place needs a disc's room (it was
    /// taken for room that the build gets back). M6.1214: a DVD's needs no more (it needed one of its VOB files more, which
    /// were in its folder and its image), unless its menus are more than half of it: they are in both at once. A disc folder
    /// takes the place of the one before, not of the transcodes kept in it.
    #[test]
    fn an_image_that_is_there_makes_no_room() -> Result<(), Box<dyn std::error::Error>> {
        const VOB: u64 = 1 << 30;
        let dir = disccraft_test_support::TempDir::new("room-needed")?;
        let write = |path: PathBuf, bytes: usize| -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
            std::fs::write(path, vec![0; bytes])
        };
        let needs_for = |kind: DiscKind, output: OutputKind, name: &str, disc: (u64, u64)| {
            let options = BuildOptions {
                output,
                path: dir.join(name),
                cache: None,
                audio_language: None,
                project_cache: None,
            };
            room_needed(kind, &options, disc)
        };
        let needs = |output: OutputKind, name: &str, disc: (u64, u64)| {
            needs_for(DiscKind::Dvd, output, name, disc)
        };
        let menus = 1_000_000;
        assert_eq!(needs(OutputKind::Folder, "new", (4 * VOB, menus)), 4 * VOB);
        assert_eq!(needs(OutputKind::Iso, "new.iso", (4 * VOB, menus)), 4 * VOB);
        assert_eq!(needs(OutputKind::Ddp, "new", (4 * VOB, menus)), 4 * VOB);
        assert_eq!(needs(OutputKind::Iso, "new.iso", (1_000, 700)), 1_400);
        // A Blu-ray's clips that are not written straight into its image are in its folder too, one at a time.
        let blu_ray = needs_for(DiscKind::BluRay, OutputKind::Iso, "new.iso", (4 * VOB, 0));
        assert_eq!(blu_ray, 4 * VOB + crate::LEAST_APART);

        let image = dir.join("disc.iso");
        write(image.clone(), 900)?;
        assert_eq!(
            needs(OutputKind::Iso, "disc.iso", (4 * VOB, menus)),
            4 * VOB
        );
        // What a build left that ended with the program.
        write(
            crate::image_folder(&image).join("VIDEO_TS/VTS_01_1.VOB"),
            300,
        )?;
        write(crate::image_part(&image), 200)?;
        assert_eq!(
            needs(OutputKind::Iso, "disc.iso", (4 * VOB, menus)),
            4 * VOB - 500
        );

        let folder = dir.join("disc");
        write(folder.join("VIDEO_TS/VTS_01_1.VOB"), 400)?;
        write(folder.join("BDMV/STREAM/00001.m2ts"), 100)?;
        write(folder.join("disc.cache/0123.m2v"), 5_000)?;
        assert_eq!(needs(OutputKind::Folder, "disc", (1_000, 100)), 500);
        write(folder.join("AUDIO_TS/large.AOB"), 800)?;
        assert_eq!(needs(OutputKind::Folder, "disc", (1_000, 100)), 0);

        // The old master goes before the new one is written, and after its folder (the menus) is.
        let ddp = dir.join("master");
        write(crate::work_folder(&ddp).join("VIDEO_TS/VTS_01_1.VOB"), 300)?;
        write(ddp.join("DDPID"), 100)?;
        assert_eq!(needs(OutputKind::Ddp, "master", (1_000, 400)), 600);
        write(ddp.join("IMAGE.DAT"), 4_000)?;
        assert_eq!(needs(OutputKind::Ddp, "master", (1_000, 400)), 100);
        Ok(())
    }
}
