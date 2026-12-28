//! M10.10 check: a built `BDMV` folder runs in the preview's HDMV interpreter as its project says: the first play
//! menu, its buttons to the title and to a chapter, the title's end action back to the menu with the button a link
//! asked for, the Top Menu key, and the title's pop-up menu. Skipped when ffmpeg (which makes the video) is not
//! available.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_bd::build_bdmv;
use disccraft_project::{DiscKind, Link, LinkStreams, Project, SubtitleDefault, Tick};
use disccraft_test_support::{ffmpeg, fixtures, make_fixture, write_fixture};
use disccraft_vm::{BdLocation, BdVm, Key, load_bdmv};
use std::path::PathBuf;
use std::process::Command;

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// Six seconds of DVD-compliant MPEG-2 (passed through). M6.1281: made beside it and moved into place, since the tests
/// of this file ask for it at once.
fn video() -> Option<PathBuf> {
    let video = fixtures().join("bd_preview.m2v");
    if video.is_file() {
        return Some(video);
    }
    let ffmpeg = ffmpeg()?;
    make_fixture(&video, |part| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc=size=720x480:rate=30000/1001", "-t", "6"])
            .args(["-vf", "setdar=4/3", "-c:v", "mpeg2video", "-b:v", "1500k"])
            .args([
                "-maxrate", "6M", "-bufsize", "1835k", "-g", "15", "-bf", "0",
            ])
            .args(["-pix_fmt", "yuv420p", "-f", "mpeg2video"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .expect("ffmpeg could not create the fixture");
    Some(video)
}

#[test]
fn a_built_disc_navigates_in_the_preview_interpreter() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.add_chapter(t, Tick(3 * TICKS_PER_SECOND), None).unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    p.add_button(
        menu,
        "Play".to_string(),
        None,
        Link::Timeline { id: t, chapter: 0 },
    )
    .unwrap();
    p.add_button(
        menu,
        "Chapter 2".to_string(),
        None,
        Link::Timeline { id: t, chapter: 1 },
    )
    .unwrap();
    // The title goes back to the menu, on its second button.
    p.timeline_mut(t).unwrap().end_action = Link::Menu {
        id: menu,
        button: Some(1),
    };
    // Its pop-up menu: one button back to the top menu.
    let popup = p.add_menu(Some("Popup".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    p.add_button(
        popup,
        "Menu".to_string(),
        None,
        Link::Menu {
            id: menu,
            button: None,
        },
    )
    .unwrap();
    p.menu_mut(popup).unwrap().popup = true;
    p.timeline_mut(t).unwrap().menu_remote = Link::Menu {
        id: popup,
        button: None,
    };
    p.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    p.settings.title_remote = Link::Menu {
        id: menu,
        button: None,
    };

    let out = fixtures().join("bd_preview_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();

    // The first play: the top menu's playlist, its first button selected.
    let mut vm = BdVm::start(&disc).unwrap();
    let BdLocation::Playing {
        playlist: menu_playlist,
        mark: 0,
    } = vm.state().location
    else {
        panic!("not in the menu: {:?}", vm.state().location);
    };
    let (shown, view) = vm.menu().unwrap();
    assert!(!shown.popup);
    let first = view.button;
    assert_eq!(shown.pages.first().unwrap().buttons.len(), 2);

    // Down and Enter: the second button plays the title from its second chapter.
    vm.press(Key::Down).unwrap();
    assert_ne!(vm.menu().unwrap().1.button, first);
    vm.press(Key::Enter).unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: 1,
            mark: 1
        }
    );

    // The pop-up over the title, and its button back to the menu.
    assert!(vm.has_popup());
    vm.popup_key();
    assert!(
        vm.menu()
            .is_some_and(|(menu, view)| menu.popup && view.open)
    );
    vm.press(Key::Enter).unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: menu_playlist,
            mark: 0
        }
    );

    // Play from the start; the end action goes back to the menu on its second button.
    let (_, view) = vm.menu().unwrap();
    if view.button != first {
        vm.press(Key::Up).unwrap();
    }
    vm.press(Key::Enter).unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: 1,
            mark: 0
        }
    );
    vm.finish().unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: menu_playlist,
            mark: 0
        }
    );
    assert_ne!(vm.menu().unwrap().1.button, first);

    // The Top Menu key from the title.
    vm.press(Key::Enter).unwrap();
    vm.top_menu().unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: menu_playlist,
            mark: 0
        }
    );
}

/// M10.26 (GitHub issue #13, as Encore builds a menu's pages): a menu's two pages are one clip whose IG has them as
/// pages 1 and 2 after page 0's auto-action button. The disc starts on the first page; its Next button turns to
/// the second page on the same play of the menu's playlist; Back turns back; the title's end action to the second
/// page's button lands there. Each page's drawing is in its buttons' states where they are (M10.28).
#[test]
fn a_menus_pages_turn_in_one_composition() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.add_chapter(t, Tick(3 * TICKS_PER_SECOND), None).unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    let page = p.add_menu_page(menu).unwrap();
    p.add_button(
        menu,
        "Play".to_string(),
        None,
        Link::Timeline { id: t, chapter: 0 },
    )
    .unwrap();
    p.add_button(
        menu,
        "Next".to_string(),
        None,
        Link::Menu {
            id: page,
            button: Some(1),
        },
    )
    .unwrap();
    p.add_button(
        page,
        "Back".to_string(),
        None,
        Link::Menu {
            id: menu,
            button: Some(1),
        },
    )
    .unwrap();
    p.add_button(
        page,
        "Chapter 2".to_string(),
        None,
        Link::Timeline { id: t, chapter: 1 },
    )
    .unwrap();
    p.timeline_mut(t).unwrap().end_action = Link::Menu {
        id: page,
        button: Some(1),
    };
    p.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };

    let out = fixtures().join("bd_pages_out");
    let _ = std::fs::remove_dir_all(&out);
    let _ = build_bdmv(&p, &out).unwrap();
    // The title's clip and one clip for both pages.
    let clips = std::fs::read_dir(out.join("BDMV/STREAM")).unwrap().count();
    assert_eq!(clips, 2);
    let disc = load_bdmv(&out).unwrap();

    // The first page, its default button.
    let mut vm = BdVm::start(&disc).unwrap();
    let BdLocation::Playing {
        playlist: menu_playlist,
        mark: 0,
    } = vm.state().location
    else {
        panic!("not in the menu: {:?}", vm.state().location);
    };
    let on_menu = BdLocation::Playing {
        playlist: menu_playlist,
        mark: 0,
    };
    let (shown, view) = vm.menu().unwrap();
    assert_eq!(shown.pages.len(), 3);
    let zero = shown.pages.first().unwrap();
    assert_eq!(zero.buttons.len(), 1);
    assert!(zero.buttons.first().unwrap().auto_action);
    // M10.28: each page's buttons carry their texts in their normal state (the page's picture under them), and
    // nothing else is drawn on these pages (no picture beside the buttons).
    for page in shown.pages.iter().skip(1) {
        assert!(
            page.buttons
                .iter()
                .all(|button| button.id < disccraft_bd::PAGE_PICTURE_BUTTON
                    && button.normal_object != 0xFFFF),
            "page {}: {:?}",
            page.id,
            page.buttons
        );
    }
    assert_eq!((view.page, view.button), (1, 0));

    // Next: the second page's Chapter 2, the same play of the menu.
    vm.press(Key::Down).unwrap();
    assert_eq!(vm.menu().unwrap().1.button, 1);
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, on_menu);
    let view = vm.menu().unwrap().1;
    assert_eq!((view.page, view.button), (2, 1));

    // Back: the first page's Next.
    vm.press(Key::Up).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, on_menu);
    let view = vm.menu().unwrap().1;
    assert_eq!((view.page, view.button), (1, 1));

    // Next, then Chapter 2 plays the title; its end comes back to the second page's Chapter 2.
    vm.press(Key::Enter).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: 1,
            mark: 1
        }
    );
    vm.finish().unwrap();
    assert_eq!(vm.state().location, on_menu);
    let view = vm.menu().unwrap().1;
    assert_eq!((view.page, view.button), (2, 1));
    if std::env::var_os("DISCCRAFT_KEEP_OUTPUT").is_none() {
        let _ = std::fs::remove_dir_all(&out);
    }
}

/// GitHub issue #13: a pop-up menu with pages pops up over the title with all of them in one composition (pages 0
/// and 1, no page of its own to turn to the page asked for). Its button to its other page turns the page while the
/// title plays on, with the button the link asks for; a button to a chapter takes the title there and closes it.
#[test]
fn a_popups_pages_turn_over_the_playing_title() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.add_chapter(t, Tick(3 * TICKS_PER_SECOND), None).unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    p.add_button(
        menu,
        "Play".to_string(),
        None,
        Link::Timeline { id: t, chapter: 0 },
    )
    .unwrap();
    // The pop-up and its second page (a page takes the first page's settings, the pop-up's among them).
    let popup = p.add_menu(Some("Scenes".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    p.menu_mut(popup).unwrap().popup = true;
    let page = p.add_menu_page(popup).unwrap();
    assert!(p.menu(page).unwrap().popup);
    p.add_button(
        popup,
        "Chapter 1".to_string(),
        None,
        Link::Timeline { id: t, chapter: 0 },
    )
    .unwrap();
    p.add_button(
        popup,
        "More".to_string(),
        None,
        Link::Menu {
            id: page,
            button: Some(1),
        },
    )
    .unwrap();
    p.add_button(
        page,
        "Back".to_string(),
        None,
        Link::Menu {
            id: popup,
            button: Some(1),
        },
    )
    .unwrap();
    p.add_button(
        page,
        "Chapter 2".to_string(),
        None,
        Link::Timeline { id: t, chapter: 1 },
    )
    .unwrap();
    // M6.579: the timeline's own "Set Pop-up Menu" (here a later page names it), its Menu remote left as a new
    // timeline has it (Return to Last Menu).
    p.timeline_mut(t).unwrap().popup_menu = Link::Menu {
        id: page,
        button: None,
    };
    assert_eq!(p.timeline(t).unwrap().menu_remote, Link::LastMenu);
    p.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    assert_eq!(disccraft_bd::popup_page_groups(&p), vec![vec![1, 2]]);

    let out = fixtures().join("bd_popup_pages_out");
    let _ = std::fs::remove_dir_all(&out);
    let _ = build_bdmv(&p, &out).unwrap();
    // The title's IG: one pop-up composition with both pages, each button drawn in its normal state, in the clip of
    // its own the title's playlist names in a sub-path (M6.585).
    let title = disccraft_bdmv::mpls::read_mpls(
        &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
    )
    .unwrap();
    let sub_clip = title.sub_paths.first().unwrap().items.first().unwrap().clip;
    let clip = std::fs::read(out.join(format!(
        "BDMV/STREAM/{}.m2ts",
        std::str::from_utf8(&sub_clip).unwrap()
    )))
    .unwrap();
    let segments: Vec<u8> = disccraft_m2tsmux::pes_payloads(&clip, disccraft_m2tsmux::IG_PID)
        .unwrap()
        .concat();
    let compositions = disccraft_pgs::read::interactive_compositions(&segments).unwrap();
    let composition = compositions.first().unwrap();
    assert!(composition.popup);
    assert_eq!(
        composition
            .pages
            .iter()
            .map(|page| page.id)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    for page in &composition.pages {
        let buttons: Vec<_> = page
            .buttons
            .iter()
            .filter(|button| button.id < disccraft_bd::PAGE_PICTURE_BUTTON)
            .collect();
        assert_eq!(buttons.len(), 2, "page {}", page.id);
        assert!(
            buttons
                .iter()
                .all(|button| button.normal_object != 0xFFFF && !button.commands.is_empty()),
            "page {}: {buttons:?}",
            page.id
        );
    }
    let disc = load_bdmv(&out).unwrap();

    // Play the title; pop up the menu: its first page, its default button.
    let mut vm = BdVm::start(&disc).unwrap();
    vm.press(Key::Enter).unwrap();
    let playing = BdLocation::Playing {
        playlist: 1,
        mark: 0,
    };
    assert_eq!(vm.state().location, playing);
    assert!(vm.has_popup());
    vm.popup_key();
    let (shown, view) = vm.menu().unwrap();
    assert!(shown.popup);
    assert_eq!(shown.pages.len(), 2);
    assert_eq!((view.page, view.button), (0, 0));

    // More: the second page's Chapter 2, over the same play of the title.
    vm.press(Key::Down).unwrap();
    assert_eq!(vm.menu().unwrap().1.button, 1);
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, playing);
    let (shown, view) = vm.menu().unwrap();
    assert!(shown.popup && view.open);
    assert_eq!((view.page, view.button), (1, 1));

    // Back: the first page's More.
    vm.press(Key::Up).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, playing);
    let view = vm.menu().unwrap().1;
    assert_eq!((view.page, view.button), (0, 1));

    // More, then Chapter 2: the title's second chapter, the pop-up closed.
    vm.press(Key::Enter).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(
        vm.state().location,
        BdLocation::Playing {
            playlist: 1,
            mark: 1
        }
    );
    assert!(vm.menu().is_none());
    if std::env::var_os("DISCCRAFT_KEEP_OUTPUT").is_none() {
        let _ = std::fs::remove_dir_all(&out);
    }
}

/// M6.849: a timeline's pop-up is over everything that plays its clip: its chapter playlists (all their entries) and
/// the version of it for younger viewers, which had none.
#[test]
fn a_timelines_pop_up_is_over_its_chapter_playlists_and_parental_versions() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.add_chapter(t, Tick(3 * TICKS_PER_SECOND), None).unwrap();
    p.timeline_mut(t).unwrap().parental_chapters = vec![disccraft_project::ParentalChapter {
        chapter: 1,
        level: 4,
        alternative: v,
    }];
    let list = p.add_chapter_playlist(t, None).unwrap();
    for chapter in [1, 0] {
        let _ = p.add_chapter_playlist_entry(list, chapter, None).unwrap();
    }
    let popup = p.add_menu(Some("Scenes".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    p.menu_mut(popup).unwrap().popup = true;
    for chapter in 0..2 {
        let link = Link::Timeline { id: t, chapter };
        p.add_button(popup, format!("{chapter}"), None, link)
            .unwrap();
    }
    p.timeline_mut(t).unwrap().popup_menu = Link::Menu {
        id: popup,
        button: None,
    };
    p.settings.first_play = Link::chapter_playlist(list);

    let dir = disccraft_test_support::TempDir::new("popup-lists").unwrap();
    let _ = build_bdmv(&p, dir.path()).unwrap();
    let disc = load_bdmv(dir.path()).unwrap();
    // The title, its chapter playlist and its version below level 4 (2 is the alternative video's), every play item of
    // each with the same pop-up.
    for number in [1, 3, 4] {
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(dir.path().join(format!("BDMV/PLAYLIST/0000{number}.mpls"))).unwrap(),
        )
        .unwrap();
        assert_eq!(list.sub_paths.len(), 1, "playlist {number}");
        assert!(
            list.items
                .iter()
                .all(|item| item.streams.ig.len() == 1 && item.streams.ig_sub_path == Some(0)),
            "playlist {number}"
        );
        assert!(
            dir.path()
                .join(format!("BDMV/BACKUP/PLAYLIST/0000{number}.mpls"))
                .is_file()
        );
    }
    let at = |vm: &BdVm<'_>| vm.state().location;
    let playing = |playlist, mark| BdLocation::Playing { playlist, mark };
    let mut vm = BdVm::start(&disc).unwrap();
    assert_eq!(at(&vm), playing(3, 0));
    assert!(vm.has_popup());
    vm.popup_key();
    vm.press(Key::Down).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(at(&vm), playing(1, 1));
    // A player set to eight years: the timeline's own version for it.
    let mut vm = BdVm::start_with_player(&disc, (None, None), Some(8)).unwrap();
    vm.popup_key();
    vm.press(Key::Enter).unwrap();
    assert_eq!(at(&vm), playing(4, 0));
    assert!(vm.has_popup());
}

/// M6.942: a slideshow whose Remote Menu is a pop-up menu has it over its slides, as a timeline does, on every play item
/// of a show whose slides wait for the viewer too; a menu that is no pop-up does not come over them. The setting did
/// nothing on a Blu-ray.
#[test]
fn a_slideshows_remote_menu_pops_up_over_it() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("popup-slides").unwrap();
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let show = p.add_slideshow(Some("Show".to_string())).unwrap();
    for colour in ["red", "blue"] {
        let slide = dir.path().join(format!("{colour}.png"));
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("color={colour}:size=320x240"))
            .args(["-frames:v", "1"])
            .arg(&slide)
            .status()
            .unwrap();
        assert!(made.success());
        let slide = p.add_asset(&slide).unwrap();
        let _ = p.add_slide(show, slide, Tick(TICKS_PER_SECOND)).unwrap();
    }
    p.slideshow_mut(show).unwrap().manual_advance = true;
    let popup = p.add_menu(Some("Go".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    let again = Link::Slideshow { id: show };
    p.add_button(popup, "Again".to_string(), None, again.clone())
        .unwrap();
    p.slideshow_mut(show).unwrap().menu_remote = Link::Menu {
        id: popup,
        button: None,
    };
    p.settings.first_play = again;

    for pops_up in [true, false] {
        p.menu_mut(popup).unwrap().popup = pops_up;
        let out = dir.path().join(format!("out-{pops_up}"));
        let _ = build_bdmv(&p, &out).unwrap();
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        assert!(!list.items.is_empty());
        assert_eq!(list.sub_paths.len(), usize::from(pops_up));
        for item in &list.items {
            assert_eq!(item.streams.ig.len(), usize::from(pops_up));
        }
        let disc = load_bdmv(&out).unwrap();
        let mut vm = BdVm::start(&disc).unwrap();
        assert_eq!(vm.has_popup(), pops_up);
        if pops_up {
            vm.popup_key();
            vm.press(Key::Enter).unwrap();
            let playing = BdLocation::Playing {
                playlist: 1,
                mark: 0,
            };
            assert_eq!(vm.state().location, playing);
        }
    }
}

/// M6.543: a title with a parental level asks the player's parental setting (PSR13, an age): a player set below
/// its age plays what the title names in its place, one set to it or older (or with no setting) plays the title; a
/// disc level the player is below stops it before anything plays.
#[test]
fn a_title_asks_the_players_age() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let main = p.add_timeline(v, Some("Main".to_string())).unwrap();
    let kids = p.add_timeline(v, Some("Kids".to_string())).unwrap();
    // Level 4 (thirteen); below it, the other title plays instead.
    let timeline = p.timeline_mut(main).unwrap();
    timeline.parental_level = Some(4);
    timeline.parental_alternative = Link::Timeline {
        id: kids,
        chapter: 0,
    };
    p.settings.first_play = Link::Timeline {
        id: main,
        chapter: 0,
    };

    let out = fixtures().join("bd_parental_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let playing = |age: Option<u8>| {
        BdVm::start_with_player(&disc, (None, None), age)
            .unwrap()
            .state()
            .location
    };
    let main_playlist = playing(None);
    assert!(
        matches!(main_playlist, BdLocation::Playing { .. }),
        "{main_playlist:?}"
    );
    assert_eq!(playing(Some(13)), main_playlist);
    assert_eq!(playing(Some(30)), main_playlist);
    let instead = playing(Some(10));
    assert!(matches!(instead, BdLocation::Playing { .. }), "{instead:?}");
    assert_ne!(instead, main_playlist);

    // The disc's own level (7: eighteen) stops a player of thirteen before anything plays; one of eighteen plays.
    p.settings.parental_level = 7;
    let out = fixtures().join("bd_parental_disc_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let start = |age: Option<u8>| {
        BdVm::start_with_player(&disc, (None, None), age)
            .unwrap()
            .state()
            .location
    };
    assert!(
        !matches!(start(Some(13)), BdLocation::Playing { .. }),
        "{:?}",
        start(Some(13))
    );
    assert!(matches!(start(Some(18)), BdLocation::Playing { .. }));
}

/// M6.548: a timeline's parental chapter on a Blu-ray: a player of the chapter's age or older (or with no setting)
/// plays the title's own playlist; a younger one another playlist of the same chapters with the alternative video in
/// place of that chapter, from the title's start and from a chapter link alike.
#[test]
fn a_parental_chapter_plays_its_version_by_age() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    // The alternative: the same video as another file (another asset).
    let alternative = fixtures().join("bd_parental_alternative.m2v");
    write_fixture(&alternative, std::fs::read(&video).unwrap()).unwrap();
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_asset(&alternative).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    p.add_chapter(t, Tick(2 * TICKS_PER_SECOND), None).unwrap();
    p.add_chapter(t, Tick(4 * TICKS_PER_SECOND), None).unwrap();
    // Chapter 2 (index 1) for level 6 (seventeen); below it, the alternative.
    p.timeline_mut(t).unwrap().parental_chapters = vec![disccraft_project::ParentalChapter {
        chapter: 1,
        level: 6,
        alternative: a,
    }];
    p.settings.first_play = Link::Timeline { id: t, chapter: 0 };

    let out = fixtures().join("bd_parental_chapter_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let playing = |age: Option<u8>| {
        BdVm::start_with_player(&disc, (None, None), age)
            .unwrap()
            .state()
            .location
    };
    let own = playing(None);
    let BdLocation::Playing {
        playlist: own_playlist,
        mark: 0,
    } = own
    else {
        panic!("not playing the title: {own:?}");
    };
    assert_eq!(playing(Some(17)), own);
    let BdLocation::Playing {
        playlist: version,
        mark: 0,
    } = playing(Some(13))
    else {
        panic!("not playing a version");
    };
    assert_ne!(version, own_playlist);
    // The version's playlist has the title's three chapters.
    let list = disccraft_bdmv::mpls::read_mpls(
        &std::fs::read(out.join("BDMV/PLAYLIST").join(format!("{version:05}.mpls"))).unwrap(),
    )
    .unwrap();
    assert_eq!(list.marks.len(), 3);
    assert_eq!(list.items.len(), 3);
    assert_ne!(list.items[1].clip, list.items[0].clip);
    assert_eq!(list.items[2].clip, list.items[0].clip);

    // A link to chapter 3 plays it in the version for the player's age.
    p.settings.first_play = Link::Timeline { id: t, chapter: 2 };
    let out = fixtures().join("bd_parental_chapter_link_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let from = |age: Option<u8>| {
        BdVm::start_with_player(&disc, (None, None), age)
            .unwrap()
            .state()
            .location
    };
    assert_eq!(
        from(None),
        BdLocation::Playing {
            playlist: own_playlist,
            mark: 2
        }
    );
    assert_eq!(
        from(Some(10)),
        BdLocation::Playing {
            playlist: version,
            mark: 2
        }
    );
}

/// M6.1378: a timeline with parental versions runs its chapters' end actions on a Blu-ray, as one without them does and
/// as the DVD does: each version plays in parts, and the part that ends with a chapter that has an end action goes
/// where that end action does, whatever the player's age. A link to a later chapter plays it in the part of the
/// version for the player's age, with the alternative video in place of the parental chapter.
#[test]
fn a_parental_versions_chapters_run_their_end_actions() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let alternative = fixtures().join("bd_parental_alternative.m2v");
    write_fixture(&alternative, std::fs::read(&video).unwrap()).unwrap();
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_asset(&alternative).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    let other = p.add_timeline(v, Some("Other".to_string())).unwrap();
    p.add_chapter(t, Tick(2 * TICKS_PER_SECOND), None).unwrap();
    p.add_chapter(t, Tick(4 * TICKS_PER_SECOND), None).unwrap();
    let found = p.timeline_mut(t).unwrap();
    // Chapter 2 (index 1) for level 6 (seventeen); below it, the alternative.
    found.parental_chapters = vec![disccraft_project::ParentalChapter {
        chapter: 1,
        level: 6,
        alternative: a,
    }];
    // Chapter 1 ends in the other timeline.
    found.chapters[0].end_action = Link::Timeline {
        id: other,
        chapter: 0,
    };
    p.timeline_mut(other).unwrap().end_action = Link::Stop;
    p.settings.first_play = Link::Timeline { id: t, chapter: 0 };

    let out = fixtures().join("bd_parental_end_action_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let mut firsts = Vec::new();
    for age in [None, Some(17), Some(13)] {
        let mut vm = BdVm::start_with_player(&disc, (None, None), age).unwrap();
        let BdLocation::Playing { playlist, mark: 0 } = vm.state().location else {
            panic!("{age:?}: not playing the title: {:?}", vm.state().location);
        };
        firsts.push(playlist);
        vm.finish().unwrap();
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 2,
                mark: 0
            },
            "{age:?}: chapter 1's end action plays the other timeline"
        );
    }
    assert_eq!(firsts[0], firsts[1]);
    assert_ne!(firsts[0], firsts[2], "the version's own part");

    // Chapter 3 from a link: in the part after chapter 1, the alternative's clip first for a younger player.
    p.settings.first_play = Link::Timeline { id: t, chapter: 2 };
    let out = fixtures().join("bd_parental_end_action_link_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let part = |age: Option<u8>| {
        let vm = BdVm::start_with_player(&disc, (None, None), age).unwrap();
        let BdLocation::Playing { playlist, mark } = vm.state().location else {
            panic!("{age:?}: not playing: {:?}", vm.state().location);
        };
        assert_eq!(mark, 1, "{age:?}: chapter 3 is the part's second");
        disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(
                out.join("BDMV/PLAYLIST")
                    .join(format!("{playlist:05}.mpls")),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let (own, version) = (part(None), part(Some(13)));
    assert_eq!(own.marks.len(), 2);
    assert_eq!(version.marks.len(), 2);
    assert_eq!(version.items.len(), 2);
    assert_ne!(version.items[0].clip, own.items[0].clip, "the alternative");
    assert_eq!(version.items[1].clip, own.items[0].clip);
}

/// M6.1256: Encore's test of docs/encore-behavior.md 9.41 on a built Blu-ray: b ends at a with audio 3 and subtitle 2,
/// and b's override plays a again with audio 2 and subtitle 3 when a ends. The player has those streams as a starts.
#[test]
fn end_actions_and_overrides_choose_the_streams() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_timeline(v, Some("a".to_string())).unwrap();
    let b = p.add_timeline(v, Some("b".to_string())).unwrap();
    let to_a = Link::Timeline { id: a, chapter: 0 };
    p.timeline_mut(a).unwrap().end_action = Link::Stop;
    let found = p.timeline_mut(b).unwrap();
    found.end_action = to_a.clone();
    found.end_action_streams = LinkStreams {
        audio: Some(3),
        subtitle: SubtitleDefault::Stream(2),
    };
    found.override_link = Some(to_a);
    found.override_streams = LinkStreams {
        audio: Some(2),
        subtitle: SubtitleDefault::Stream(3),
    };
    p.settings.first_play = Link::Timeline { id: b, chapter: 0 };

    let out = fixtures().join("bd_end_streams_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    let b_plays = vm.state().location;
    assert!(matches!(b_plays, BdLocation::Playing { .. }), "{b_plays:?}");
    vm.finish().unwrap();
    let a_plays = vm.state().location;
    assert!(matches!(a_plays, BdLocation::Playing { .. }), "{a_plays:?}");
    assert_ne!(a_plays, b_plays);
    assert_eq!((vm.state().audio, vm.state().subtitle), (3, (true, 2)));
    vm.finish().unwrap();
    assert_eq!(vm.state().location, a_plays);
    assert_eq!((vm.state().audio, vm.state().subtitle), (2, (true, 3)));
}

/// M6.1615 (docs/encore-behavior.md 9.143): on a built Blu-ray, the disc's override beside a first play that shows a
/// menu that ends (a still menu of 2 seconds whose end action plays a). Shown by the first play, the menu goes to the
/// override (b, with audio 2) in place of its end action; shown again (at b's end, or at a's end after its Play
/// button), it goes to its end action. Before, the override was not built for a menu (Encore's own Blu-ray writes it
/// and never goes there; its DVD goes there, as here).
#[test]
fn the_disc_override_replaces_the_end_of_a_first_play_menu() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_timeline(v, Some("a".to_string())).unwrap();
    let b = p.add_timeline(v, Some("b".to_string())).unwrap();
    let to_a = Link::Timeline { id: a, chapter: 0 };
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    let to_menu = Link::Menu {
        id: menu,
        button: None,
    };
    p.menu_mut(menu).unwrap().buttons.clear();
    p.add_button(menu, "Play".to_string(), None, to_a.clone())
        .unwrap();
    let found = p.menu_mut(menu).unwrap();
    found.end_action = to_a;
    found.duration_seconds = Some(2);
    for id in [a, b] {
        p.timeline_mut(id).unwrap().end_action = to_menu.clone();
    }
    p.settings.first_play = to_menu;
    p.settings.first_play_override = Some(Link::Timeline { id: b, chapter: 0 });
    p.settings.first_play_override_streams = LinkStreams {
        audio: Some(2),
        subtitle: SubtitleDefault::NoChange,
    };
    assert_eq!(p.first_play_menu_that_ends(), Some(menu));

    let out = fixtures().join("bd_first_menu_override_out");
    let _ = std::fs::remove_dir_all(&out);
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    let menu_plays = vm.state().location;
    assert!(vm.menu().is_some(), "{menu_plays:?}");
    let audio = vm.state().audio;
    assert_ne!(audio, 2);
    // Shown by the first play: the override, with its audio.
    vm.finish().unwrap();
    let b_plays = vm.state().location;
    assert!(matches!(b_plays, BdLocation::Playing { .. }), "{b_plays:?}");
    assert_ne!(b_plays, menu_plays);
    assert_eq!(vm.state().audio, 2);
    // Shown again at b's end: its end action.
    vm.finish().unwrap();
    assert_eq!(vm.state().location, menu_plays);
    vm.finish().unwrap();
    let a_plays = vm.state().location;
    assert!(matches!(a_plays, BdLocation::Playing { .. }), "{a_plays:?}");
    assert_ne!(a_plays, b_plays);
    assert_ne!(a_plays, menu_plays);
    // The Play button from the first play's menu, then a's end: its end action too.
    let mut vm = BdVm::start(&disc).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, a_plays);
    vm.finish().unwrap();
    assert_eq!(vm.state().location, menu_plays);
    vm.finish().unwrap();
    assert_eq!(vm.state().location, a_plays);
}

/// M6.1262: the other links of docs/encore-behavior.md 9.46 on a built Blu-ray. The disc's override plays b after a
/// with audio 2 and subtitle 3; the Top Menu key (the Title button) selects audio 3 with subtitles off; the Play
/// button's override plays b after a with audio 3 and subtitle 2; and the List button's playlist plays a with audio 2
/// and subtitle 3, then b with audio 1 and subtitles off.
#[test]
fn the_other_links_choose_the_streams() {
    use disccraft_project::PlaylistItem;
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let streams = |audio, subtitle| LinkStreams {
        audio: Some(audio),
        subtitle,
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_timeline(v, Some("a".to_string())).unwrap();
    let b = p.add_timeline(v, Some("b".to_string())).unwrap();
    let to_a = Link::Timeline { id: a, chapter: 0 };
    let to_b = Link::Timeline { id: b, chapter: 0 };
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    let playlist = p.add_playlist(None).unwrap();
    p.add_button(menu, "Play".to_string(), None, to_a.clone())
        .unwrap();
    p.add_button(
        menu,
        "List".to_string(),
        None,
        Link::Playlist { id: playlist },
    )
    .unwrap();
    let button = p.menu_mut(menu).unwrap().buttons.first_mut().unwrap();
    button.override_link = Some(to_b.clone());
    button.override_streams = streams(3, SubtitleDefault::Stream(2));
    p.add_playlist_entry_with(
        playlist,
        PlaylistItem::Timeline(a),
        None,
        streams(2, SubtitleDefault::Stream(3)),
    )
    .unwrap();
    p.add_playlist_entry_with(
        playlist,
        PlaylistItem::Timeline(b),
        None,
        streams(1, SubtitleDefault::Off),
    )
    .unwrap();
    for id in [a, b] {
        p.timeline_mut(id).unwrap().end_action = Link::Stop;
    }
    p.settings.first_play = to_a;
    p.settings.first_play_override = Some(to_b);
    p.settings.first_play_override_streams = streams(2, SubtitleDefault::Stream(3));
    p.settings.title_remote = Link::Menu {
        id: menu,
        button: None,
    };
    p.settings.title_remote_streams = streams(3, SubtitleDefault::Off);

    let out = fixtures().join("bd_link_streams_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    let a_plays = vm.state().location;
    assert!(matches!(a_plays, BdLocation::Playing { .. }), "{a_plays:?}");
    // The disc's override.
    vm.finish().unwrap();
    let b_plays = vm.state().location;
    assert_ne!(b_plays, a_plays);
    assert_eq!((vm.state().audio, vm.state().subtitle), (2, (true, 3)));
    // The Title button.
    vm.top_menu().unwrap();
    let menu_plays = vm.state().location;
    assert!(vm.menu().is_some_and(|(menu, _)| !menu.popup));
    assert_eq!(vm.state().audio, 3);
    assert!(!vm.state().subtitle.0);
    // The Play button's override.
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, a_plays);
    vm.finish().unwrap();
    assert_eq!(vm.state().location, b_plays);
    assert_eq!((vm.state().audio, vm.state().subtitle), (3, (true, 2)));
    // The playlist's items.
    vm.top_menu().unwrap();
    assert_eq!(vm.state().location, menu_plays);
    vm.press(Key::Down).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(vm.state().location, a_plays);
    assert_eq!((vm.state().audio, vm.state().subtitle), (2, (true, 3)));
    vm.finish().unwrap();
    assert_eq!(vm.state().location, b_plays);
    assert_eq!(vm.state().audio, 1);
    assert!(!vm.state().subtitle.0);
}

/// M6.1265: a Title button that names a timeline, as Encore's can: on a built Blu-ray the Top Menu key plays b from
/// its start with audio 2 and subtitles off, not a menu.
#[test]
fn the_top_menu_key_plays_the_title_buttons_timeline() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let a = p.add_timeline(v, Some("a".to_string())).unwrap();
    let b = p.add_timeline(v, Some("b".to_string())).unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    p.add_button(
        menu,
        "Play".to_string(),
        None,
        Link::Timeline { id: a, chapter: 0 },
    )
    .unwrap();
    for id in [a, b] {
        p.timeline_mut(id).unwrap().end_action = Link::Stop;
    }
    p.settings.first_play = Link::Timeline { id: a, chapter: 0 };
    p.settings.title_remote = Link::Timeline { id: b, chapter: 0 };
    p.settings.title_remote_streams = LinkStreams {
        audio: Some(2),
        subtitle: SubtitleDefault::Off,
    };

    let out = fixtures().join("bd_title_button_out");
    let _ = build_bdmv(&p, &out).unwrap();
    let disc = load_bdmv(&out).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    let a_plays = vm.state().location;
    assert!(matches!(a_plays, BdLocation::Playing { .. }), "{a_plays:?}");
    vm.top_menu().unwrap();
    let b_plays = vm.state().location;
    assert!(matches!(b_plays, BdLocation::Playing { .. }), "{b_plays:?}");
    assert_ne!(b_plays, a_plays);
    assert!(vm.menu().is_none());
    assert_eq!(vm.state().audio, 2);
    assert!(!vm.state().subtitle.0);
}

/// M6.1266: a link to an entry of a chapter playlist plays the list from that entry's mark, as Encore's Blu-ray: the
/// first play from the second entry, a button to the third (a chapter that is in the list twice, which Encore's own
/// Blu-ray plays from the first of the two) and one to the first; the list's end action then comes as after a whole list.
#[test]
fn a_link_to_an_entry_plays_the_chapter_playlist_from_its_mark() {
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    for seconds in [2, 4] {
        p.add_chapter(t, Tick(seconds * TICKS_PER_SECOND), None)
            .unwrap();
    }
    let list = p.add_chapter_playlist(t, None).unwrap();
    for chapter in [2, 0, 2] {
        let _ = p.add_chapter_playlist_entry(list, chapter, None).unwrap();
    }
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    let entry = |entry| Link::ChapterPlaylist {
        id: list,
        entry: Some(entry),
    };
    for (row, link) in [entry(2), entry(0), Link::chapter_playlist(list)]
        .into_iter()
        .enumerate()
    {
        p.add_button(menu, format!("{row}"), None, link).unwrap();
    }
    p.chapter_playlist_mut(list).unwrap().end_action = Link::Menu {
        id: menu,
        button: None,
    };
    p.settings.first_play = entry(1);

    let dir = disccraft_test_support::TempDir::new("entry-links").unwrap();
    let _ = build_bdmv(&p, dir.path()).unwrap();
    let disc = load_bdmv(dir.path()).unwrap();
    let mut vm = BdVm::start(&disc).unwrap();
    // Playlist 1 is the timeline, 2 the chapter playlist (a mark for each entry).
    let at = |vm: &BdVm<'_>| vm.state().location;
    let playing = |mark| BdLocation::Playing { playlist: 2, mark };
    assert_eq!(at(&vm), playing(1));
    let to_menu = |vm: &mut BdVm<'_>| {
        vm.finish().unwrap();
        assert!(vm.menu().is_some(), "{:?}", vm.state().location);
    };
    to_menu(&mut vm);
    vm.press(Key::Enter).unwrap();
    assert_eq!(at(&vm), playing(2));
    to_menu(&mut vm);
    vm.press(Key::Down).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(at(&vm), playing(0));
    to_menu(&mut vm);
    vm.press(Key::Down).unwrap();
    vm.press(Key::Down).unwrap();
    vm.press(Key::Enter).unwrap();
    assert_eq!(at(&vm), playing(0));
}

/// M6.1274: a playlist's item that plays a timeline from a chapter, or a chapter playlist from an entry, plays its title's
/// playlist from that mark (PlayPLatMK), as Encore's Blu-ray plays such an item from the mark; then the next item, and
/// after the last the playlist's end action. A random list's entry plays the list from its start.
#[test]
fn a_playlist_item_plays_from_its_chapter_or_entry() {
    use disccraft_project::{PlaybackOrder, PlaylistItem};
    let Some(video) = video() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    let v = p.add_asset(&video).unwrap();
    let t = p.add_timeline(v, Some("Main".to_string())).unwrap();
    for seconds in [2, 4] {
        p.add_chapter(t, Tick(seconds * TICKS_PER_SECOND), None)
            .unwrap();
    }
    let list = p.add_chapter_playlist(t, None).unwrap();
    for chapter in [2, 0, 2] {
        let _ = p.add_chapter_playlist_entry(list, chapter, None).unwrap();
    }
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    p.add_button(menu, "Play".to_string(), None, Link::NotSet)
        .unwrap();
    let playlist = p.add_playlist(None).unwrap();
    for item in [
        PlaylistItem::TimelineChapter { id: t, chapter: 2 },
        PlaylistItem::ChapterPlaylistEntry { id: list, entry: 1 },
        PlaylistItem::ChapterPlaylistEntry { id: list, entry: 2 },
        PlaylistItem::Timeline(t),
    ] {
        let _ = p.add_playlist_entry(playlist, item, None).unwrap();
    }
    p.playlists.get_mut(&playlist).unwrap().end_action = Link::Menu {
        id: menu,
        button: None,
    };
    p.settings.first_play = Link::Playlist { id: playlist };

    let played = |p: &Project| {
        let dir = disccraft_test_support::TempDir::new("item-marks").unwrap();
        let _ = build_bdmv(p, dir.path()).unwrap();
        let disc = load_bdmv(dir.path()).unwrap();
        let mut vm = BdVm::start(&disc).unwrap();
        let mut at = Vec::new();
        while vm.menu().is_none() && at.len() < 8 {
            match vm.state().location {
                BdLocation::Playing { playlist, mark } => at.push((playlist, mark)),
                other => panic!("{other:?}"),
            }
            vm.finish().unwrap();
        }
        assert!(vm.menu().is_some(), "{:?}", vm.state().location);
        at
    };
    // Playlist 1 is the timeline, 2 the chapter playlist (a mark for each entry).
    assert_eq!(played(&p), vec![(1, 2), (2, 1), (2, 2), (1, 0)]);
    p.set_chapter_playlist_order(list, PlaybackOrder::Random)
        .unwrap();
    let random = played(&p);
    assert_eq!(random.first(), Some(&(1, 2)));
    assert_eq!(random.last(), Some(&(1, 0)));
    assert!(
        random[1..random.len() - 1]
            .iter()
            .all(|(playlist, _)| *playlist == 2),
        "{random:?}"
    );
}
