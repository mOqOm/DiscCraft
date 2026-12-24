//! M6.1390 check: a still menu that stays longer than a DVD cell's still time (254 seconds) before its end action
//! (docs/encore-behavior.md 9.104). On a DVD it is the menu's cell several times in a row, each with a still time; on a Blu-ray
//! disc the play item's still time.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_ifo::Pgc;
use disccraft_project::{DiscKind, Link, MAX_MENU_SECONDS, MenuId, Project, Tick, VideoStandard};
use disccraft_test_support::TempDir;
use std::path::{Path, PathBuf};

const SECOND: Tick = Tick(254_016_000_000);

/// A disc of a slide and of still menus of 254, 255, 600 and the most seconds, each going on to the first one, and one that
/// is held.
fn project(dir: &Path, kind: DiscKind, standard: VideoStandard) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.standard = standard;
    let slide = project.add_asset(&crate::faults::slide_file(dir)).unwrap();
    let show = project.add_slideshow(None).unwrap();
    project.add_slide(show, slide, SECOND).unwrap();
    let mut ids: Vec<MenuId> = Vec::new();
    for seconds in [
        Some(254),
        Some(255),
        Some(600),
        Some(MAX_MENU_SECONDS),
        None,
    ] {
        let id = project.add_menu(None).unwrap();
        ids.push(id);
        let link = first(&ids);
        project
            .add_button(id, "First".to_owned(), None, link.clone())
            .unwrap();
        let menu = project.menu_mut(id).unwrap();
        menu.duration_seconds = seconds;
        menu.end_action = link;
    }
    project.settings.first_play = first(&ids);
    let problems = project.check();
    let wrong = problems
        .iter()
        .find(|problem| problem.code == "menuDuration");
    assert!(wrong.is_none(), "{wrong:?}");
    project
}

fn first(menus: &[MenuId]) -> Link {
    Link::Menu {
        id: menus[0],
        button: None,
    }
}

fn built(project: &Project, dir: &Path) -> PathBuf {
    let path = dir.join("disc");
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: path.clone(),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    build(project, &options).unwrap();
    let checked = disccraft_vm::verify_disc(&path);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    path
}

/// The PGCs of the menus with cells.
fn dvd_menus(disc: &Path) -> Vec<Pgc> {
    let vmgi = std::fs::read(disc.join("VIDEO_TS").join("VIDEO_TS.IFO")).unwrap();
    let menus = disccraft_ifo::read_vmgi(&vmgi).unwrap().menus.unwrap();
    let pgcs = menus.pgcs.into_iter().map(|menu| menu.pgc);
    pgcs.filter(|pgc| !pgc.cells.is_empty()).collect()
}

#[test]
fn a_dvd_menu_stays_as_long_as_it_says() {
    for standard in [VideoStandard::Ntsc, VideoStandard::Pal] {
        let dir = TempDir::new("long-menus-dvd").unwrap();
        let project = project(dir.path(), DiscKind::Dvd, standard);
        let disc = built(&project, dir.path());
        let read = disccraft_vm::load_video_ts(&disc.join("VIDEO_TS")).unwrap();
        assert_eq!(read, disccraft_dvd::disc_model(&project).unwrap());

        let pgcs = dvd_menus(&disc);
        let stills = |menu: usize| -> Vec<u8> {
            let cells = &pgcs[menu].cells;
            let first = (cells[0].first_sector, cells[0].last_sector);
            // The same picture and highlights each time.
            assert!(
                cells
                    .iter()
                    .all(|cell| (cell.first_sector, cell.last_sector) == first)
            );
            cells.iter().map(|cell| cell.still_time).collect()
        };
        assert_eq!(stills(0), [254]);
        assert_eq!(stills(1), [254, 1]);
        assert_eq!(stills(2), [254, 254, 91]);
        assert_eq!(stills(4), [255]);
        let most = stills(3);
        // Each picture is there for 0.4 s, then its still time.
        let seconds: f64 = most.iter().map(|still| f64::from(*still) + 0.4).sum();
        assert!((seconds - f64::from(MAX_MENU_SECONDS)).abs() < 1.0);
        assert_eq!((most.len(), most.iter().max()), (255, Some(&254)));
    }
}

#[test]
fn a_blu_ray_menu_stays_as_long_as_it_says() {
    let dir = TempDir::new("long-menus-bd").unwrap();
    let project = project(dir.path(), DiscKind::BluRay, VideoStandard::Ntsc);
    let disc = built(&project, dir.path());
    let mut stills = Vec::new();
    for entry in std::fs::read_dir(disc.join("BDMV").join("PLAYLIST")).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        let list = disccraft_bdmv::mpls::read_mpls(&bytes).unwrap();
        let menu = list.items.iter().filter(|item| item.still_mode != 0);
        stills.extend(menu.map(|item| (item.still_mode, item.still_time)));
    }
    stills.sort_unstable();
    assert_eq!(stills, [(1, 254), (1, 255), (1, 600), (1, 64_800), (2, 0)]);
}
