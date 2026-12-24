//! M6.1375 check: what Project Check tells of as an error and a disc can be made with does not stop a build, as Encore
//! CS6's does not stop at it after Ignore and Continue (docs/encore-behavior.md 9.98): links that lead to nothing (from
//! buttons, their overrides, end actions, the first play), buttons over each other and past the frame's edge, more buttons
//! than a DVD's menu page holds, menus without buttons, a slideshow without slides, a chapter playlist without entries and
//! one with entries of chapters that are gone (M6.1392). The disc passes the structural check, a DVD's reads back as the
//! Project Preview has it, and its commands are those that Encore writes in such places.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use disccraft_build::{BuildOptions, OutputKind, build, certain_stops};
use disccraft_project::{
    DiscKind, Link, MenuBackground, MenuId, PlaylistItem, Project, Rect, Tick, TimelineId,
};
use disccraft_test_support::TempDir;
use std::path::{Path, PathBuf};

const SECOND: i64 = 254_016_000_000;

/// A picture for a slide.
pub(crate) fn slide_file(dir: &Path) -> PathBuf {
    let picture = dir.join("slide.png");
    let file = std::io::BufWriter::new(std::fs::File::create(&picture).unwrap());
    let mut encoder = png::Encoder::new(file, 64, 48);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 64 * 48 * 3]).unwrap();
    writer.finish().unwrap();
    picture
}

/// A disc with one of each fault, and the ids of its menus: the main one, one without buttons, one without buttons that goes
/// on after two seconds, and one of forty buttons.
fn project(dir: &Path, kind: DiscKind) -> (Project, [MenuId; 4]) {
    let picture = slide_file(dir);
    let mut project = Project::default();
    project.settings.kind = kind;
    let slide = project.add_asset(&picture).unwrap();
    let show = project.add_slideshow(Some("Film".to_owned())).unwrap();
    project.add_slide(show, slide, Tick(SECOND)).unwrap();
    let blank = project.add_slideshow(Some("Blank".to_owned())).unwrap();
    let nothing = project.add_empty_timeline(Some("Nothing".to_owned()));
    let nothing = nothing.unwrap();
    let best = project.add_chapter_playlist(nothing, None).unwrap();
    // (M6.1392: two entries of chapters that are gone.)
    let lost = project.add_chapter_playlist(nothing, None).unwrap();
    let found = project.chapter_playlists.get_mut(&lost).unwrap();
    found.chapters = vec![9, 0, 7];
    let list = project.add_playlist(None).unwrap();
    for item in [
        PlaylistItem::Slideshow(show),
        PlaylistItem::Slideshow(blank),
    ] {
        project.add_playlist_entry(list, item, None).unwrap();
    }

    let mut menu = |name: &str| project.add_menu(Some(name.to_owned())).unwrap();
    let ids = [menu("Main"), menu("Bare"), menu("Brief"), menu("Many")];
    let [main, bare, brief, many] = ids;
    let gone = Link::Timeline {
        id: TimelineId(99),
        chapter: 0,
    };
    let to = |id: MenuId, button: Option<u32>| Link::Menu { id, button };
    let links = [
        Link::Slideshow { id: show },
        gone.clone(),
        to(bare, Some(5)),
        Link::Slideshow { id: blank },
        Link::chapter_playlist(best),
        Link::Playlist { id: list },
        to(many, Some(38)),
        to(brief, None),
    ];
    for (index, link) in (0_u16..).zip(links) {
        let rect = Rect {
            x: 40 + 170 * (index % 4),
            y: 60 + 100 * (index / 4),
            w: 140,
            h: 60,
        };
        let name = format!("B{index}");
        project.add_button(main, name, Some(rect), link).unwrap();
    }
    // Over the first one, and half past the frame.
    for (x, y) in [(60, 80), (660, 400)] {
        let rect = Rect {
            x,
            y,
            w: 140,
            h: 60,
        };
        let link = Link::Slideshow { id: show };
        let index = project
            .add_button(main, "More".to_owned(), Some(rect), link)
            .unwrap();
        let _ = index;
    }
    let found = project.menu_mut(main).unwrap();
    found.buttons[0].override_link = Some(Link::Playlist { id: 99 });
    let found = project.menu_mut(brief).unwrap();
    found.duration_seconds = Some(2);
    found.end_action = Link::Slideshow { id: show };
    found.background = MenuBackground::Color { color: [0, 0, 90] };
    let rect = Rect {
        x: 40,
        y: 20,
        w: 120,
        h: 30,
    };
    let first = project
        .add_button(many, "Back".to_owned(), Some(rect), to(main, None))
        .unwrap();
    let _ = first;
    let found = project.menu_mut(many).unwrap();
    let button = found.buttons[0].clone();
    found.buttons = (0..40_u16)
        .map(|index| disccraft_project::Button {
            rect: Rect {
                x: 40 + 160 * (index % 4),
                y: 20 + 44 * (index / 4),
                ..rect
            },
            ..button.clone()
        })
        .collect();
    let found = project.slideshows.get_mut(&show).unwrap();
    found.end_action = gone.clone();
    project.settings.first_play = to(main, Some(77));
    project.settings.title_remote = gone;
    (project, ids)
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
    let report = build(project, &options).unwrap();
    assert_eq!(report.left_off, []);
    let checked = disccraft_vm::verify_disc(&path);
    assert!(checked.problems.is_empty(), "{:?}", checked.problems);
    path
}

#[test]
fn a_dvd_is_built_with_its_faults() {
    let dir = TempDir::new("faults-dvd").unwrap();
    let (project, [main, bare, brief, many]) = project(dir.path(), DiscKind::Dvd);
    let errors = project.check().into_iter();
    let errors = errors.filter(|problem| problem.severity == disccraft_project::Severity::Error);
    let codes: std::collections::BTreeSet<String> = errors.map(|problem| problem.code).collect();
    let expected = [
        "buttonOutOfFrame",
        "buttonsOverlap",
        "missingTarget",
        "tooManyButtons",
    ];
    assert!(codes.iter().map(String::as_str).eq(expected), "{codes:?}");
    assert_eq!(certain_stops(&project), []);

    let disc = built(&project, dir.path());
    let read = disccraft_vm::load_video_ts(&disc.join("VIDEO_TS")).unwrap();
    assert_eq!(read, disccraft_dvd::disc_model(&project).unwrap());
    let place = |menu: MenuId| project.menus.keys().position(|id| *id == menu).unwrap();
    let pgcn = |menu: MenuId| u16::try_from(place(menu) + 1).unwrap();
    let of = |menu: MenuId| &read.vmgm[place(menu)];
    let command = |button: usize| of(main).buttons[button].command;
    let shown = |menu: MenuId| disccraft_nav::link_pgcn(pgcn(menu));
    // The first play (a button that is not there) and the button to nothing show the main menu, the button to a menu's lost
    // button that menu, and that to a button past the page's last one its menu.
    assert_eq!(
        read.first_play,
        [disccraft_nav::jump_ss_vmgm_pgcn(pgcn(main))]
    );
    assert_eq!(command(1), shown(main));
    assert_eq!(command(2), shown(bare));
    assert_eq!(command(6), shown(many));
    assert_eq!(command(7), shown(brief));
    let buttons = [main, bare, brief, many].map(|menu| of(menu).buttons.len());
    assert_eq!(buttons, [10, 0, 0, 36]);
    // The film and the empty playlist's timeline, the slideshow left empty, the chapter playlist left empty, and that with
    // entries of chapters that are gone, which has the one that is there.
    assert_eq!(read.titles.len(), 5);
}

#[test]
fn a_blu_ray_is_built_with_its_faults() {
    let dir = TempDir::new("faults-bd").unwrap();
    let (mut project, _) = project(dir.path(), DiscKind::BluRay);
    // And a pop-up menu without buttons, which opens over no title.
    let popup = project.add_menu(Some("Pop-up".to_owned())).unwrap();
    project.menu_mut(popup).unwrap().popup = true;
    let titles = project.timelines.values_mut();
    for title in titles {
        title.popup_menu = Link::Menu {
            id: popup,
            button: None,
        };
    }
    assert_eq!(certain_stops(&project), []);
    let disc = disccraft_vm::load_bdmv(&built(&project, dir.path())).unwrap();
    let menus = disc
        .playlists
        .values()
        .filter_map(|list| list.menu.as_ref());
    let menus: Vec<_> = menus.collect();
    assert!(menus.iter().all(|menu| !menu.popup));
    let pages: Vec<_> = menus.iter().map(|menu| &menu.pages[0]).collect();
    let [main, bare, brief, many, over] = pages[..] else {
        panic!("{} menus", pages.len())
    };
    assert_eq!((main.buttons.len(), many.buttons.len()), (10, 40));
    // The button to nothing does nothing; a menu without buttons has one that shows and does nothing.
    assert!(main.buttons[1].commands.is_empty());
    for page in [bare, brief, over] {
        let [button] = &page.buttons[..] else {
            panic!("one button")
        };
        assert!(button.commands.is_empty());
        assert_eq!(button.selected_object, 0xFFFF);
    }
}
