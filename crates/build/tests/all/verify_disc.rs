//! M6.710 check (GitHub issue #47): the structural check of a built disc (`disccraft_vm::verify_disc`) passes a small
//! DVD and a small Blu-ray that DiscCraft builds (a slideshow of two pictures and a menu, nothing made by ffmpeg),
//! from their folders and from their images; on copies with a defect put in, it finds the defect and names the same
//! file and object (and the same problems) in the folder and in an image of it: a missing referenced file, a
//! truncated control table, a cell past its VOBS and a first-play jump to a title that is not there (DVD); a chapter
//! mark outside its play item and First Playback or Top Menu pointing at a movie object that is not there (HDMV).
//! M6.714: a title set's own menus in a menu VOBS (as another tool lays them out) pass, and a menu cell past that VOBS
//! is named. Hostile IFO, MPLS, CLPI, index and movie object files never make it panic. M6.1532: a folder that holds a
//! DVD and a Blu-ray built one after the other says so, and the check is of the one asked for. M6.1775: the check of the
//! streams reads a DVD's VOBs, and tells a sequence header that is not as the video attributes of its VOBS say.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use disccraft_build::{BuildOptions, OutputKind, Source, build, build_from_source, other_discs};
use disccraft_project::{DiscKind, Link, Project, Tick};
use disccraft_test_support::TempDir;
use disccraft_udf::image::{ImageFile, dvd_file_order, write_dvd_iso};
use disccraft_udf::tree::{TreeFile, write_udf250_iso_with_dirs};
use disccraft_vm::{
    DiscFormat, Severity, VerifyReport, verify_disc, verify_disc_as, verify_streams,
};

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// A small solid PNG (a slide).
fn solid_png(path: &Path, rgb: [u8; 3]) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, 64, 48);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let pixels: Vec<u8> = rgb.iter().copied().cycle().take(64 * 48 * 3).collect();
    writer.write_image_data(&pixels).unwrap();
}

/// A slideshow of two one-second slides (a chapter each) and a menu of two buttons that the disc starts with.
fn project(dir: &Path, kind: DiscKind) -> Project {
    let red = dir.join("red.png");
    let blue = dir.join("blue.png");
    solid_png(&red, [200, 30, 30]);
    solid_png(&blue, [30, 30, 200]);
    let mut project = Project::default();
    project.settings.kind = kind;
    let red = project.add_asset(&red).unwrap();
    let blue = project.add_asset(&blue).unwrap();
    let slides = project.add_slideshow(Some("Slides".to_string())).unwrap();
    project
        .add_slide(slides, red, Tick(TICKS_PER_SECOND))
        .unwrap();
    project
        .add_slide(slides, blue, Tick(TICKS_PER_SECOND))
        .unwrap();
    let menu = project.add_menu(Some("Top".to_string())).unwrap();
    project.menu_mut(menu).unwrap().buttons.clear();
    project
        .add_button(
            menu,
            "Play".to_string(),
            None,
            Link::Slideshow { id: slides },
        )
        .unwrap();
    project
        .add_button(
            menu,
            "Again".to_string(),
            None,
            Link::Menu {
                id: menu,
                button: Some(0),
            },
        )
        .unwrap();
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    project
}

/// Builds `project` as a folder and as an image (one cache: the image takes the folder's transcodes).
fn built(project: &Project, dir: &Path) -> (PathBuf, PathBuf) {
    let cache = Some(dir.join("cache"));
    let folder = dir.join("folder");
    let iso = dir.join("disc.iso");
    for (output, path) in [(OutputKind::Folder, &folder), (OutputKind::Iso, &iso)] {
        build(
            project,
            &BuildOptions {
                output,
                path: path.clone(),
                cache: cache.clone(),
                audio_language: None,
                project_cache: None,
            },
        )
        .unwrap();
    }
    (folder, iso)
}

/// The errors of a report: kind, file and object.
fn errors(report: &VerifyReport) -> BTreeSet<(String, String, String)> {
    report
        .problems
        .iter()
        .filter(|problem| problem.severity == Severity::Error)
        .map(|problem| {
            (
                problem.kind.to_string(),
                problem.file.clone(),
                problem.object.clone(),
            )
        })
        .collect()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A DVD image of the disc folder `disc`, as the build lays one out.
fn dvd_image(disc: &Path, iso: &Path) {
    let video_ts = disc.join("VIDEO_TS");
    let names: Vec<String> = std::fs::read_dir(&video_ts)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let files: Vec<ImageFile> = dvd_file_order(&names)
        .into_iter()
        .map(|name| ImageFile {
            source: video_ts.join(&name),
            name,
        })
        .collect();
    write_dvd_iso(&files, "CHECK", iso, 0).unwrap();
}

fn tree_files(root: &Path, folder: &Path, out: &mut Vec<TreeFile>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            tree_files(root, &path, out);
        } else {
            let relative = path.strip_prefix(root).unwrap();
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(TreeFile {
                path: parts.join("/"),
                source: path,
            });
        }
    }
}

/// A Blu-ray image of the disc folder `disc`.
fn bd_image(disc: &Path, iso: &Path) {
    let mut files = Vec::new();
    tree_files(disc, disc, &mut files);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    write_udf250_iso_with_dirs(&files, &[], "CHECK", iso, 0).unwrap();
}

/// A copy of `base` changed by `change`, and an image of it made by `image`: their reports, which have the same
/// errors, among them `expected` (kind, file, object).
fn defect(
    dir: &Path,
    base: &Path,
    name: &str,
    image: fn(&Path, &Path),
    change: impl FnOnce(&Path),
    expected: (&str, &str, &str),
) {
    let copy = dir.join(name);
    copy_tree(base, &copy);
    change(&copy);
    let iso = dir.join(format!("{name}.iso"));
    image(&copy, &iso);
    let (in_folder, in_image) = (verify_disc(&copy), verify_disc(&iso));
    let expected = (
        expected.0.to_string(),
        expected.1.to_string(),
        expected.2.to_string(),
    );
    assert!(
        errors(&in_folder).contains(&expected),
        "{name}: {expected:?} not found in the folder: {:#?}",
        in_folder.problems
    );
    assert_eq!(
        errors(&in_folder),
        errors(&in_image),
        "{name}: the folder and the image differ:\n{:#?}\n{:#?}",
        in_folder.problems,
        in_image.problems
    );
}

fn passes(report: &VerifyReport, what: &str) {
    assert!(report.problems.is_empty(), "{what}: {:#?}", report.problems);
    assert!(report.passed());
}

fn count(report: &VerifyReport, what: &str) -> usize {
    report
        .checked
        .iter()
        .find(|(name, _)| *name == what)
        .map_or(0, |(_, count)| *count)
}

/// Every hostile variant of `file` in a copy of the disc `base`: the check never panics.
fn hostile(dir: &Path, base: &Path, file: &str) {
    let copy = dir.join("hostile");
    let _ = std::fs::remove_dir_all(&copy);
    copy_tree(base, &copy);
    let target = copy.join(file);
    let data = std::fs::read(&target).unwrap();
    disccraft_test_support::hostile::for_each_variant_at(&data, 25, 20, |what, variant| {
        std::fs::write(&target, variant).unwrap();
        let report = verify_disc(&copy);
        assert!(
            report.format.is_some(),
            "{file}, {what}: the disc was not told"
        );
    });
}

#[test]
fn a_built_dvd_passes_and_each_defect_is_named_alike_in_its_folder_and_image() {
    let dir = TempDir::new("verify-dvd").unwrap();
    let (folder, iso) = built(&project(&dir, DiscKind::Dvd), &dir);
    let (in_folder, in_image) = (verify_disc(&folder), verify_disc(&iso));
    passes(&in_folder, "the folder");
    passes(&in_image, "the image");
    passes(
        &verify_disc(&folder.join("VIDEO_TS")),
        "the VIDEO_TS folder",
    );
    assert_eq!(in_folder.checked, in_image.checked);
    assert_eq!(count(&in_folder, "title sets"), 1);
    assert!(count(&in_folder, "cells") >= 3, "{:?}", in_folder.checked);
    assert_eq!(count(&in_folder, "buttons"), 2, "{:?}", in_folder.checked);

    // A missing referenced file: the title VOBS.
    defect(
        &dir,
        &folder,
        "no-vob",
        dvd_image,
        |disc| std::fs::remove_file(disc.join("VIDEO_TS").join("VTS_01_1.VOB")).unwrap(),
        ("missing-file", "VIDEO_TS/VTS_01_1.VOB", ""),
    );
    // A truncated control table: the title set's IFO a sector short.
    defect(
        &dir,
        &folder,
        "short-ifo",
        dvd_image,
        |disc| {
            let ifo = disc.join("VIDEO_TS").join("VTS_01_0.IFO");
            let data = std::fs::read(&ifo).unwrap();
            std::fs::write(&ifo, &data[..data.len() - 2048]).unwrap();
        },
        ("truncated", "VIDEO_TS/VTS_01_0.IFO", ""),
    );
    // The last cell of the title past the end of the title VOBS (in the IFO and its BUP).
    let vtsi = disccraft_ifo::read_vtsi(
        &std::fs::read(folder.join("VIDEO_TS").join("VTS_01_0.IFO")).unwrap(),
    )
    .unwrap();
    let cells = vtsi.pgcs[0].cells.len();
    defect(
        &dir,
        &folder,
        "cell-past-vobs",
        dvd_image,
        |disc| {
            let mut vtsi = vtsi.clone();
            let past = vtsi.title_vobs_sectors + 10;
            vtsi.pgcs[0].cells.last_mut().unwrap().last_sector = past;
            let data = disccraft_ifo::write_vtsi(&vtsi).unwrap();
            for name in ["VTS_01_0.IFO", "VTS_01_0.BUP"] {
                std::fs::write(disc.join("VIDEO_TS").join(name), &data).unwrap();
            }
        },
        (
            "range",
            "VIDEO_TS/VTS_01_0.IFO",
            &format!("title PGC 1, cell {cells}"),
        ),
    );
    // The first play jumps to a title the disc does not have.
    let vmgi = disccraft_ifo::read_vmgi(
        &std::fs::read(folder.join("VIDEO_TS").join("VIDEO_TS.IFO")).unwrap(),
    )
    .unwrap();
    let line = vmgi.first_play.pre.len() + 1;
    defect(
        &dir,
        &folder,
        "jump-to-nothing",
        dvd_image,
        |disc| {
            let mut vmgi = vmgi.clone();
            vmgi.first_play
                .pre
                .push(disccraft_ifo::VmCommand([0x30, 0x02, 0, 0, 0, 9, 0, 0]));
            let data = disccraft_ifo::write_vmgi(&vmgi).unwrap();
            for name in ["VIDEO_TS.IFO", "VIDEO_TS.BUP"] {
                std::fs::write(disc.join("VIDEO_TS").join(name), &data).unwrap();
            }
        },
        (
            "reference",
            "VIDEO_TS/VIDEO_TS.IFO",
            &format!("first play PGC, pre command {line}"),
        ),
    );

    // M6.714: a title set with its own menus in a menu VOBS, as another tool lays them out (the VMGM's menus copied
    // into VTS 1, `VTS_01_0.VOB` a copy of `VIDEO_TS.VOB`): it passes in its folder and its image, and a menu cell past
    // that VOBS is named alike in both.
    let vmgm = vmgi.menus.clone().unwrap();
    let with_menus = |disc: &Path, past: bool| {
        let video_ts = disc.join("VIDEO_TS");
        std::fs::copy(video_ts.join("VIDEO_TS.VOB"), video_ts.join("VTS_01_0.VOB")).unwrap();
        let mut pgcs: Vec<disccraft_ifo::VtsMenuPgc> = vmgm
            .pgcs
            .iter()
            .enumerate()
            .map(|(index, menu)| disccraft_ifo::VtsMenuPgc {
                entry: (index == 0).then_some(disccraft_ifo::ROOT_MENU),
                pgc: menu.pgc.clone(),
            })
            .collect();
        if past {
            let menu = pgcs
                .iter_mut()
                .find(|menu| !menu.pgc.cells.is_empty())
                .unwrap();
            menu.pgc.cells[0].last_sector = vmgm.vobs_sectors + 10;
        }
        let mut vtsi = vtsi.clone();
        vtsi.menus = Some(disccraft_ifo::VtsMenus {
            language: *b"en",
            pgcs,
            cells: vmgm.cells.clone(),
            vobu_starts: vmgm.vobu_starts.clone(),
            vobs_sectors: vmgm.vobs_sectors,
            attributes: None,
        });
        let data = disccraft_ifo::write_vtsi(&vtsi).unwrap();
        for name in ["VTS_01_0.IFO", "VTS_01_0.BUP"] {
            std::fs::write(video_ts.join(name), &data).unwrap();
        }
    };
    let menus_folder = dir.join("vtsm");
    copy_tree(&folder, &menus_folder);
    with_menus(&menus_folder, false);
    let menus_iso = dir.join("vtsm.iso");
    dvd_image(&menus_folder, &menus_iso);
    let (menus_in_folder, menus_in_image) = (verify_disc(&menus_folder), verify_disc(&menus_iso));
    passes(&menus_in_folder, "title set menus in the folder");
    passes(&menus_in_image, "title set menus in the image");
    assert!(
        count(&menus_in_folder, "cells") > count(&in_folder, "cells"),
        "{:?}",
        menus_in_folder.checked
    );
    // M6.715: the preview reads those menus as the title set's (their buttons from VTS_01_0.VOB, as the VMGM's from
    // VIDEO_TS.VOB), and DiscCraft's own disc as before (no title set menus); the MENU key during the title calls the
    // set's root menu, whose first button plays the slideshow.
    assert!(
        disccraft_vm::load_video_ts(&folder.join("VIDEO_TS"))
            .unwrap()
            .title_sets
            .iter()
            .all(|set| set.menus.is_empty())
    );
    let model = disccraft_vm::load_video_ts(&menus_folder.join("VIDEO_TS")).unwrap();
    let set = &model.title_sets[0];
    assert_eq!(
        (set.menus.as_slice(), set.root()),
        (model.vmgm.as_slice(), Some(1))
    );
    assert_eq!(set.titles, [1]);
    let playing = disccraft_vm::Location::Title {
        title: 1,
        chapter: 1,
    };
    let mut vm = disccraft_vm::Vm::restore(&model, playing).unwrap();
    assert!(matches!(
        *vm.menu_key().unwrap(),
        disccraft_vm::Location::VtsMenu {
            vts: 1,
            pgcn: 1,
            button: 1
        }
    ));
    assert!(matches!(
        *vm.press(disccraft_vm::Key::Enter).unwrap(),
        disccraft_vm::Location::Title { title: 1, .. }
    ));
    let with_cells = vmgm
        .pgcs
        .iter()
        .position(|menu| !menu.pgc.cells.is_empty())
        .unwrap();
    defect(
        &dir,
        &folder,
        "vtsm-cell-past-vobs",
        dvd_image,
        |disc| with_menus(disc, true),
        (
            "range",
            "VIDEO_TS/VTS_01_0.IFO",
            &format!("VTSM PGC {}, cell 1", with_cells + 1),
        ),
    );

    // M6.717: a VMGM of commands only, as another tool may make it (a title menu that jumps on to a title set's): the
    // title set's menus as above, the VMGM's PGCs without cells and no VIDEO_TS.VOB. It passes in its folder and its
    // image, the preview reads it, and a VIDEO_TS.VOB left beside it is a warning.
    let commands_folder = dir.join("vmgm-commands");
    copy_tree(&menus_folder, &commands_folder);
    let video_ts = commands_folder.join("VIDEO_TS");
    let menu_vob = std::fs::read(video_ts.join("VIDEO_TS.VOB")).unwrap();
    std::fs::remove_file(video_ts.join("VIDEO_TS.VOB")).unwrap();
    let mut commands = vmgi.clone();
    let menus = commands.menus.as_mut().unwrap();
    for menu in &mut menus.pgcs {
        menu.pgc.cells.clear();
        menu.pgc.program_entry_cells.clear();
        menu.pgc.cell_commands.clear();
    }
    menus.cells.clear();
    menus.vobu_starts.clear();
    menus.vobs_sectors = 0;
    let sectors = u32::try_from(disccraft_ifo::vmgi_sectors(&commands).unwrap()).unwrap();
    for title in &mut commands.titles {
        title.vts_start_sector = sectors * 2 + disccraft_ifo::BUP_GAP_SECTORS;
    }
    let data = disccraft_ifo::write_vmgi(&commands).unwrap();
    for name in ["VIDEO_TS.IFO", "VIDEO_TS.BUP"] {
        std::fs::write(video_ts.join(name), &data).unwrap();
    }
    let commands_iso = dir.join("vmgm-commands.iso");
    dvd_image(&commands_folder, &commands_iso);
    passes(
        &verify_disc(&commands_folder),
        "a VMGM of commands only in the folder",
    );
    passes(
        &verify_disc(&commands_iso),
        "a VMGM of commands only in the image",
    );
    let model = disccraft_vm::load_video_ts(&video_ts).unwrap();
    assert_eq!(model.vmgm.len(), vmgm.pgcs.len());
    assert!(model.vmgm.iter().all(|menu| !menu.has_cells));
    std::fs::write(video_ts.join("VIDEO_TS.VOB"), menu_vob).unwrap();
    let left = verify_disc(&commands_folder);
    assert!(left.passed(), "{:#?}", left.problems);
    assert!(
        left.problems
            .iter()
            .any(|problem| problem.severity == Severity::Warning
                && problem.file == "VIDEO_TS/VIDEO_TS.VOB"),
        "{:#?}",
        left.problems
    );

    // M6.718: another tool's cell command: the title's last cell jumps to the VMGM's first menu PGC. The disc passes,
    // the preview's model has it and runs it when the title ends; a cell naming a command the PGC lacks is a
    // reference error, named alike in the folder and the image.
    let with_cell_command = |disc: &Path, number: u8| {
        let mut vtsi = vtsi.clone();
        let pgc = &mut vtsi.pgcs[0];
        pgc.cell_commands = vec![disccraft_ifo::VmCommand([
            0x30, 0x06, 0x00, 0x01, 0x00, 0xC0, 0x00, 0x00,
        ])];
        pgc.cells.last_mut().unwrap().command = 1;
        let mut data = disccraft_ifo::write_vtsi(&vtsi).unwrap();
        if number != 1 {
            // The first cell's byte 3, which the writer keeps to the commands there are: VTS_PGCITI (sector at 0x0CC),
            // its first PGC (offset at +12), the PGC's cell playback table (offset at 0xE8).
            let be16 = |at: usize| usize::from(u16::from_be_bytes([data[at], data[at + 1]]));
            let be32 = |at: usize| {
                usize::try_from(u32::from_be_bytes([
                    data[at],
                    data[at + 1],
                    data[at + 2],
                    data[at + 3],
                ]))
                .unwrap()
            };
            let table = be32(0x0CC) * 2048;
            let pgc = table + be32(table + 12);
            let play = pgc + be16(pgc + 0xE8);
            data[play + 3] = number;
        }
        for name in ["VTS_01_0.IFO", "VTS_01_0.BUP"] {
            std::fs::write(disc.join("VIDEO_TS").join(name), &data).unwrap();
        }
    };
    let cell_folder = dir.join("cell-command");
    copy_tree(&folder, &cell_folder);
    with_cell_command(&cell_folder, 1);
    passes(&verify_disc(&cell_folder), "a cell command");
    let model = disccraft_vm::load_video_ts(&cell_folder.join("VIDEO_TS")).unwrap();
    assert_eq!(model.titles[0].cell_commands.len(), 1);
    let chapters = model.titles[0].chapters;
    let mut vm = disccraft_vm::Vm::restore(
        &model,
        disccraft_vm::Location::Title {
            title: 1,
            chapter: chapters,
        },
    )
    .unwrap();
    assert!(matches!(
        *vm.finish_title().unwrap(),
        disccraft_vm::Location::Menu { pgcn: 1, .. }
    ));
    defect(
        &dir,
        &folder,
        "cell-command-past",
        dvd_image,
        |disc| with_cell_command(disc, 9),
        ("reference", "VIDEO_TS/VTS_01_0.IFO", "title PGC 1, cell 1"),
    );

    for file in ["VIDEO_TS/VIDEO_TS.IFO", "VIDEO_TS/VTS_01_0.IFO"] {
        hostile(&dir, &folder, file);
    }
    hostile(&dir, &menus_folder, "VIDEO_TS/VTS_01_0.IFO");
}

/// The playlist with the most marks (the slideshow's, a mark a slide).
fn marked_playlist(disc: &Path) -> String {
    let folder = disc.join("BDMV").join("PLAYLIST");
    let mut best = (0, String::new());
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        let outline =
            disccraft_bdmv::outline::read_outline(&std::fs::read(&path).unwrap()).unwrap();
        if outline.marks.len() > best.0 {
            best = (
                outline.marks.len(),
                path.file_name().unwrap().to_string_lossy().into_owned(),
            );
        }
    }
    assert!(best.0 >= 2, "no playlist with two marks");
    best.1
}

/// Writes `data` as `BDMV/<name>` and its copy under `BDMV/BACKUP`.
fn put_both(disc: &Path, name: &str, data: &[u8]) {
    for path in [
        disc.join("BDMV").join(name),
        disc.join("BDMV").join("BACKUP").join(name),
    ] {
        std::fs::write(path, data).unwrap();
    }
}

#[test]
fn a_built_blu_ray_passes_and_each_defect_is_named_alike_in_its_folder_and_image() {
    let dir = TempDir::new("verify-bd").unwrap();
    let (folder, iso) = built(&project(&dir, DiscKind::BluRay), &dir);
    let (in_folder, in_image) = (verify_disc(&folder), verify_disc(&iso));
    passes(&in_folder, "the folder");
    passes(&in_image, "the image");
    passes(&verify_disc(&folder.join("BDMV")), "the BDMV folder");
    assert_eq!(in_folder.checked, in_image.checked);
    assert!(count(&in_folder, "marks") >= 2, "{:?}", in_folder.checked);
    assert!(count(&in_folder, "menus") >= 1, "{:?}", in_folder.checked);
    assert!(count(&in_folder, "buttons") >= 2, "{:?}", in_folder.checked);

    let playlist = marked_playlist(&folder);
    let playlist_file = format!("BDMV/PLAYLIST/{playlist}");
    let outline = disccraft_bdmv::outline::read_outline(
        &std::fs::read(folder.join("BDMV").join("PLAYLIST").join(&playlist)).unwrap(),
    )
    .unwrap();
    let clip = outline.items[0].clip.clone();

    // A missing referenced file: the slideshow's stream file.
    defect(
        &dir,
        &folder,
        "no-stream",
        bd_image,
        |disc| {
            std::fs::remove_file(
                disc.join("BDMV")
                    .join("STREAM")
                    .join(format!("{clip}.m2ts")),
            )
            .unwrap();
        },
        ("missing-file", &format!("BDMV/STREAM/{clip}.m2ts"), ""),
    );
    // A truncated control table: the playlist cut in half (its copy stays whole).
    defect(
        &dir,
        &folder,
        "short-playlist",
        bd_image,
        |disc| {
            let path = disc.join("BDMV").join("PLAYLIST").join(&playlist);
            let data = std::fs::read(&path).unwrap();
            std::fs::write(&path, &data[..data.len() / 2]).unwrap();
        },
        ("truncated", &playlist_file, ""),
    );
    // The second mark past the end of its play item: PlayListMark (start address at byte 12): length (4), count
    // (2), then 14 bytes a mark with its time 4 bytes in.
    let item_end = outline.items[usize::from(outline.marks[1].play_item)].out_time;
    defect(
        &dir,
        &folder,
        "mark-outside",
        bd_image,
        |disc| {
            let path = disc.join("BDMV").join("PLAYLIST").join(&playlist);
            let mut data = std::fs::read(&path).unwrap();
            let marks = u32::from_be_bytes(data[12..16].try_into().unwrap()) as usize;
            let at = marks + 6 + 14 + 4;
            data[at..at + 4].copy_from_slice(&(item_end + 450_000).to_be_bytes());
            put_both(disc, &format!("PLAYLIST/{playlist}"), &data);
        },
        ("range", &playlist_file, "mark 2"),
    );
    // First Playback and Top Menu to a movie object that is not there.
    let index = disccraft_bdmv::index::read_index(
        &std::fs::read(folder.join("BDMV").join("index.bdmv")).unwrap(),
    )
    .unwrap();
    for (name, object) in [
        ("first-playback", "First Playback"),
        ("top-menu", "Top Menu"),
    ] {
        let mut changed = index.clone();
        if name == "first-playback" {
            changed.first_playback = 999;
        } else {
            changed.top_menu = 999;
        }
        let data = disccraft_bdmv::index::write_index(&changed).unwrap();
        defect(
            &dir,
            &folder,
            name,
            bd_image,
            |disc| put_both(disc, "index.bdmv", &data),
            ("reference", "BDMV/index.bdmv", object),
        );
    }

    // Hostile navigation files (without the stream files, whose menus need not be read each time).
    let light = dir.join("light");
    copy_tree(&folder, &light);
    std::fs::remove_dir_all(light.join("BDMV").join("STREAM")).unwrap();
    let clip_info = format!("BDMV/CLIPINF/{clip}.clpi");
    for file in [
        "BDMV/index.bdmv",
        "BDMV/MovieObject.bdmv",
        playlist_file.as_str(),
        clip_info.as_str(),
    ] {
        hostile(&dir, &light, file);
    }
}

/// M6.1775: the check of the streams (`check-disc --streams`) reads the video of a built DVD's VOBs too, each sequence
/// header against the video attributes of its VOBS (the disc's menus' and the title set's titles'): a built DVD passes,
/// and tells what each VOBS is, in its folder and its image. A copy whose title has a sequence header of 16:9 in the 4:3
/// title set, and one of another of a DVD's sizes, has them told alike in its folder and its image: an error and a
/// warning, and where the headers change. (Before, nothing of the VOBs was read: they passed.)
#[test]
fn a_built_dvds_video_is_checked_against_its_attributes() {
    let dir = TempDir::new("verify-dvd-video").unwrap();
    let (folder, iso) = built(&project(&dir, DiscKind::Dvd), &dir);
    let said = |report: &VerifyReport| -> Vec<(Severity, String, String)> {
        let problems = report.problems.iter();
        let told = problems.map(|problem| {
            (
                problem.severity,
                problem.file.clone(),
                problem.message.clone(),
            )
        });
        told.collect()
    };
    let mut facts = Vec::new();
    for disc in [&folder, &iso] {
        let report = verify_streams(disc);
        passes(&report, &disc.display().to_string());
        assert_eq!(count(&report, "VOBS"), 2, "{:?}", report.checked);
        let all: Vec<String> = report
            .streams
            .iter()
            .flat_map(|stream| stream.lines.clone())
            .collect();
        assert!(
            all.contains(&"a title set's titles (VTS): VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x480 (NTSC), 4:3".to_string()),
            "{all:#?}"
        );
        assert!(
            all.contains(&"the disc's menus (VMGM): VIDEO_TS.IFO's VMGM_V_ATR says MPEG-2, 720x480 (NTSC), 4:3".to_string()),
            "{all:#?}"
        );
        facts.push(report.streams);
    }
    assert_eq!(facts[0], facts[1]);

    let vob = |copy: &Path| copy.join("VIDEO_TS").join("VTS_01_1.VOB");
    let headers = |data: &[u8]| -> Vec<usize> {
        (data.windows(4).enumerate())
            .filter(|(at, code)| *code == [0, 0, 1, 0xB3] && at % 2048 + 12 < 2048)
            .map(|(at, _)| at)
            .collect()
    };
    for (name, change, wanted) in [
        (
            "wide",
            0x30_u8,
            (
                Severity::Error,
                "aspect ratio code 3 (16:9), frame rate code 4 (29.97); VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x480 (NTSC), 4:3",
            ),
        ),
        (
            "narrow",
            0x00,
            (
                Severity::Warning,
                "MPEG-2, 704x480, aspect ratio code 2 (4:3), frame rate code 4 (29.97); VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x480 (NTSC), 4:3",
            ),
        ),
    ] {
        let copy = dir.join(name);
        copy_tree(&folder, &copy);
        let mut data = std::fs::read(vob(&copy)).unwrap();
        let found = headers(&data);
        assert!(found.len() >= 2, "{name}: {found:?}");
        let at = found[1];
        if change == 0x30 {
            data[at + 7] = data[at + 7] & 0x0F | 0x30;
        } else {
            // 704 across: 0x2C0.
            data[at + 4] = 0x2C;
            data[at + 5] &= 0x0F;
        }
        std::fs::write(vob(&copy), &data).unwrap();
        let image = dir.join(format!("{name}.iso"));
        dvd_image(&copy, &image);
        assert!(
            verify_disc(&copy).passed(),
            "{name}: the structure is as it was"
        );
        let (in_folder, in_image) = (verify_streams(&copy), verify_streams(&image));
        assert_eq!(said(&in_folder), said(&in_image), "{name}");
        let told = said(&in_folder);
        let file = "VIDEO_TS/VTS_01_1.VOB".to_string();
        assert!(
            told.iter().any(
                |(severity, own, message)| (*severity, own) == (wanted.0, &file)
                    && message.contains(wanted.1)
            ),
            "{name}: {told:#?}"
        );
        assert!(
            told.iter().any(|(severity, own, message)| (*severity, own)
                == (Severity::Warning, &file)
                && message.starts_with("the sequence header says")),
            "{name}: {told:#?}"
        );
        assert_eq!(
            in_folder.passed(),
            wanted.0 == Severity::Warning,
            "{name}: {told:#?}"
        );
    }
}

/// The kinds of `report`'s problems.
fn kinds(report: &VerifyReport) -> Vec<&'static str> {
    report.problems.iter().map(|problem| problem.kind).collect()
}

/// The options of a build into `path`, with the cache in `dir`.
fn options_in(dir: &Path, output: OutputKind, path: &Path) -> BuildOptions {
    BuildOptions {
        output,
        path: path.to_path_buf(),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    }
}

/// M6.1532: a Blu-ray built in the folder of a DVD made before (and a DVD in the folder of a Blu-ray) leaves the other
/// disc as it is, and says so before the build (`other_discs`) and in its report. The check of the folder says that it
/// holds both, and which of them it checked, and checks the one asked for; an image made of that folder, or built, holds
/// one disc only, of the project's kind.
#[test]
fn a_folder_of_two_discs_keeps_both_and_says_so() {
    let dir = TempDir::new("two-discs").unwrap();
    let dvd = project(dir.path(), DiscKind::Dvd);
    let bd = project(dir.path(), DiscKind::BluRay);
    let out = dir.path().join("out");
    let folder = options_in(dir.path(), OutputKind::Folder, &out);
    assert!(other_discs(DiscKind::BluRay, &folder).is_empty());
    let report = build(&dvd, &folder).unwrap();
    assert!(report.other_discs.is_empty());
    let manager = std::fs::read(out.join("VIDEO_TS").join("VIDEO_TS.IFO")).unwrap();
    assert!(other_discs(DiscKind::Dvd, &folder).is_empty());
    assert_eq!(
        other_discs(DiscKind::BluRay, &folder),
        [out.join("VIDEO_TS")]
    );
    let iso = options_in(dir.path(), OutputKind::Iso, &out);
    assert!(other_discs(DiscKind::BluRay, &iso).is_empty());
    let report = build(&bd, &folder).unwrap();
    assert_eq!(report.other_discs, [out.join("VIDEO_TS")]);
    assert_eq!(
        std::fs::read(out.join("VIDEO_TS").join("VIDEO_TS.IFO")).unwrap(),
        manager,
        "the DVD is left as it was"
    );
    two_discs_are_checked(&out);

    // An image of the folder, as of either project, or built: the one disc.
    one_disc_in_the_images(dir.path(), &bd, DiscFormat::Hdmv, "bd.iso");
    one_disc_in_the_images(dir.path(), &dvd, DiscFormat::DvdVideo, "dvd.iso");

    // A DVD built again in the folder: the Blu-ray stays, and is told.
    let report = build(&dvd, &folder).unwrap();
    assert_eq!(
        report.other_discs,
        [out.join("BDMV"), out.join("CERTIFICATE")]
    );
    assert!(out.join("BDMV").join("index.bdmv").is_file());
}

/// The check of `out`, which holds a DVD and a Blu-ray: the DVD-Video unless the Blu-ray is asked for, and that both
/// are there, either way; its own folders say nothing of it.
fn two_discs_are_checked(out: &Path) {
    let said = |report: &VerifyReport| {
        let found = report
            .problems
            .iter()
            .find(|problem| problem.kind == "two-discs");
        found.map(|problem| (problem.severity, problem.message.clone()))
    };
    let as_found = verify_disc(out);
    assert_eq!(as_found.format, Some(DiscFormat::DvdVideo));
    let (severity, message) = said(&as_found).unwrap();
    assert_eq!(severity, Severity::Warning);
    assert!(
        message.ends_with(
            "holds both a DVD-Video (VIDEO_TS) and a Blu-ray (BDMV); this is the check of the DVD-Video"
        ),
        "{message}"
    );
    assert_eq!(as_found.errors(), 0, "{:#?}", as_found.problems);
    assert!(count(&as_found, "title sets") > 0 && count(&as_found, "play items") == 0);
    let asked = verify_disc_as(out, Some(DiscFormat::Hdmv));
    assert_eq!(asked.format, Some(DiscFormat::Hdmv));
    let (_, message) = said(&asked).unwrap();
    assert!(
        message.ends_with("this is the check of the HDMV (Blu-ray)"),
        "{message}"
    );
    assert_eq!(asked.errors(), 0, "{:#?}", asked.problems);
    assert!(count(&asked, "play items") > 0 && count(&asked, "title sets") == 0);
    assert_eq!(
        kinds(&verify_disc_as(out, Some(DiscFormat::DvdVideo))),
        kinds(&as_found)
    );
    // Its own folder (or another tool's of one kind) says nothing of it.
    passes(&verify_disc(&out.join("BDMV")), "BDMV");
    passes(&verify_disc(&out.join("VIDEO_TS")), "VIDEO_TS");
}

/// An image `name` of the folder `dir/out` of two discs, as of `project`, and one built of `project`, hold its disc
/// only; a folder made of that image beside the other disc tells of it in its report.
fn one_disc_in_the_images(dir: &Path, project: &Project, format: DiscFormat, name: &str) {
    let out = dir.join("out");
    let iso = dir.join(name);
    let report = build_from_source(
        project,
        &Source::Folder(out.clone()),
        &options_in(dir, OutputKind::Iso, &iso),
        &mut |_, _| {},
    )
    .unwrap();
    assert!(report.other_discs.is_empty());
    let image = verify_disc(&iso);
    assert_eq!(image.format, Some(format));
    passes(&image, "the image of the folder");
    // Its own file, as the image of the folder: the one built of the other project is of the other disc, which a
    // build does not replace (M6.1800).
    let built_iso = dir.join(format!("built-{name}"));
    let report = build(project, &options_in(dir, OutputKind::Iso, &built_iso)).unwrap();
    assert!(report.other_discs.is_empty());
    let image = verify_disc(&built_iso);
    assert_eq!(image.format, Some(format));
    passes(&image, "the image built");
    let folder = options_in(dir, OutputKind::Folder, &out);
    let again = build_from_source(project, &Source::Image(iso), &folder, &mut |_, _| {}).unwrap();
    let other = match format {
        DiscFormat::Hdmv => vec![out.join("VIDEO_TS")],
        _ => vec![out.join("BDMV"), out.join("CERTIFICATE")],
    };
    assert_eq!(again.other_discs, other);
}
