//! Projects put together at random (titles, slideshows, menus, playlists, chapter playlists, end actions, overrides)
//! are played on the simulated DVD player and on a small model of what their properties say, with the same random
//! remote: both must be at the same place after every key. And one project of so many menus, playlists and overrides that
//! their commands go over several program chains.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_project::{DiscKind, Link, PlaylistItem, Project, Rect, Tick};
use disccraft_test_support::TempDir;
use disccraft_vm::{Key, Location, Vm, VmError};
use std::path::Path;

use crate::navigation_model;
use navigation_model::{At, Dice, Viewer, described, random_project};

/// Where the player is, in the project's terms.
fn place(project: &Project, nav: &disccraft_nav::CompiledNav, location: Location) -> At {
    match location {
        Location::Stopped => At::Stopped,
        Location::Menu { pgcn, button } => {
            let index = usize::from(pgcn) - 1;
            At::Menu(*project.menus.keys().nth(index).expect("a menu"), button)
        }
        Location::Title { title, chapter } => {
            let timeline = nav.titles.iter().find(|found| found.title == title);
            let show = nav.slideshows.iter().find(|found| found.title == title);
            let list = nav
                .chapter_playlists
                .iter()
                .find(|found| found.title == title);
            let item = timeline
                .map(|found| PlaylistItem::Timeline(found.timeline))
                .or(show.map(|found| PlaylistItem::Slideshow(found.slideshow)))
                .or(list.map(|found| PlaylistItem::ChapterPlaylist(found.chapter_playlist)));
            At::Title(item.expect("a title"), chapter)
        }
        // M6.1301: the menus of the other aspect ratio than the first menu's, from VTSM PGC 2 on (1 is the root menu).
        Location::VtsMenu { pgcn, button, .. } => {
            let first = project.menus_wide();
            let index = usize::from(pgcn) - 2;
            let aside = project
                .menus
                .iter()
                .filter(|(_, menu)| menu.widescreen != first)
                .nth(index);
            At::Menu(*aside.expect("a menu of the other aspect ratio").0, button)
        }
    }
}

/// The project of `seed`, and the dice that go on to play it; `shaped`: its menus 4:3 or 16:9 at random (M6.1301).
fn project_of(dir: &Path, seed: u64, shaped: bool) -> (Project, Dice) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let files = (dir.join("clip.m2v"), dir.join("slide.png"));
    let step = Tick(254_016_000_000 * 10);
    let mut project = random_project(DiscKind::Dvd, (&files.0, &files.1), step, &mut dice);
    if shaped {
        let mut shapes = Dice(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
        for menu in project.menus.values_mut() {
            menu.widescreen = shapes.one_in(2);
        }
    }
    (project, dice)
}

/// Plays the project of `seed` with a random remote; what went wrong, if anything. M6.1301: `on_disc`, with menus of
/// both aspect ratios at random, played as the DVD build writes it (those of the other aspect ratio than the first
/// menu's in a title set's menus).
fn play(dir: &Path, seed: u64, on_disc: bool) -> Result<(), String> {
    let (project, mut dice) = project_of(dir, seed, on_disc);
    let model = if on_disc {
        disccraft_dvd::disc_model(&project)
    } else {
        disccraft_dvd::preview_model(&project)
    };
    let model = model.map_err(|error| format!("{error}"))?;
    let nav = disccraft_nav::compile(&project).map_err(|error| format!("{error}"))?;
    let mut viewer = Viewer::start(&project);
    let mut keys = vec!["start".to_string()];
    let mut vm = match Vm::start(&model) {
        Ok(vm) => vm,
        Err(VmError::Loop) if viewer.steps > 100 => return Ok(()),
        Err(error) => return Err(format!("start: {error}")),
    };
    for _ in 0..40 {
        // M6.1301: the hop into a title set's menus leaves GPRM11 as it was.
        if vm.gprm(11) != Some(0) {
            return Err(format!("{}: GPRM11 is {:?}", keys.join(", "), vm.gprm(11)));
        }
        let at = place(&project, &nav, *vm.location());
        if at != viewer.at {
            return Err(format!(
                "{}: the player is at {at:?}, the project says {:?}\n{}",
                keys.join(", "),
                viewer.at,
                described(&project)
            ));
        }
        viewer.steps = 0;
        let (key, done) = match at {
            At::Stopped => break,
            At::Menu(..) => match dice.below(8) {
                0 => (
                    "times out",
                    vm.time_out_menu().map(|_| viewer.menu_times_out()),
                ),
                1 => ("Title", vm.title_key().map(|_| viewer.title_key())),
                2..=4 => {
                    let key = [Key::Up, Key::Down][dice.below(2)];
                    let done = vm.press(key).map(|location| {
                        // Where the arrows lead is the routes', not tried here.
                        let button = match location {
                            Location::Menu { button, .. } | Location::VtsMenu { button, .. } => {
                                *button
                            }
                            _ => 0,
                        };
                        if let At::Menu(_, selected) = &mut viewer.at {
                            *selected = button;
                        }
                    });
                    ("arrow", done)
                }
                _ => ("Enter", vm.press(Key::Enter).map(|_| viewer.enter())),
            },
            At::Title(..) => match dice.below(7) {
                0 => ("Title", vm.title_key().map(|_| viewer.title_key())),
                1 | 2 => ("Menu", vm.menu_key().map(|_| viewer.menu_key())),
                // M6.1310: a timeline's chapter ends (its end action, Encore's chapter End Action).
                3 if matches!(at, At::Title(PlaylistItem::Timeline(_), _)) => (
                    "chapter ends",
                    vm.end_chapter().map(|_| viewer.chapter_ends()),
                ),
                _ => ("ends", vm.finish_title().map(|_| viewer.title_ends())),
            },
        };
        keys.push(key.to_string());
        match done {
            Ok(()) => {}
            Err(VmError::Loop) if viewer.steps > 100 => break,
            Err(error) => return Err(format!("{}: {error}", keys.join(", "))),
        }
    }
    Ok(())
}

#[test]
fn random_projects_play_as_their_properties_say() {
    let dir = TempDir::new("random-navigation").unwrap();
    std::fs::write(dir.path().join("clip.m2v"), b"not read").unwrap();
    std::fs::write(dir.path().join("slide.png"), b"not read").unwrap();
    let count = std::env::var("DISCCRAFT_NAV_SEEDS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(400);
    let failed: Vec<(u64, String)> = (1..=count)
        .filter_map(|seed| {
            play(dir.path(), seed, false)
                .err()
                .map(|error| (seed, error))
        })
        .collect();
    for (seed, error) in failed.iter().take(6) {
        eprintln!("seed {seed}: {error}");
    }
    assert!(
        failed.is_empty(),
        "{} of {count} projects play otherwise",
        failed.len()
    );
}

/// M6.1301: with menus of both aspect ratios, the disc the DVD build writes (those of the other aspect ratio than the
/// first menu's in a title set's menus, reached through the VMGM and GPRM11) plays as the project's properties say: the
/// first play, buttons, end actions, overrides, the Title and Menu keys, the last menu and resuming.
#[test]
fn random_projects_with_menus_of_both_aspect_ratios_play_on_the_disc_as_their_properties_say() {
    let dir = TempDir::new("random-navigation-shapes").unwrap();
    std::fs::write(dir.path().join("clip.m2v"), b"not read").unwrap();
    std::fs::write(dir.path().join("slide.png"), b"not read").unwrap();
    let count = std::env::var("DISCCRAFT_NAV_SEEDS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(400);
    let failed: Vec<(u64, String)> = (1..=count)
        .filter_map(|seed| {
            play(dir.path(), seed, true)
                .err()
                .map(|error| (seed, error))
        })
        .collect();
    // Most of the projects have menus in a title set's menus.
    let mixed = (1..=count)
        .filter(|seed| {
            let (project, _) = project_of(dir.path(), *seed, true);
            disccraft_dvd::disc_model(&project)
                .is_ok_and(|model| model.title_sets.iter().any(|set| set.menus.len() > 1))
        })
        .count();
    assert!(
        u64::try_from(mixed).unwrap() * 4 > count,
        "{mixed} of {count}"
    );
    for (seed, error) in failed.iter().take(6) {
        eprintln!("seed {seed}: {error}");
    }
    assert!(
        failed.is_empty(),
        "{} of {count} projects play otherwise",
        failed.len()
    );
}

/// M6.1266: a link to an entry of a chapter playlist plays the list from that entry to its end, as Encore's DVD: the
/// first play from the second entry, a button to the third (a chapter that is in the list twice) and one to the first;
/// the list's end action then comes as after a whole list.
#[test]
fn a_link_to_an_entry_plays_the_chapter_playlist_from_it() {
    let dir = TempDir::new("entry-links").unwrap();
    let clip = dir.path().join("clip.m2v");
    std::fs::write(&clip, b"not read").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    let video = project.add_asset(&clip).unwrap();
    let timeline = project.add_timeline(video, None).unwrap();
    for seconds in [10, 20] {
        let at = Tick(254_016_000_000 * seconds);
        let _ = project.add_chapter(timeline, at, None).unwrap();
    }
    let list = project.add_chapter_playlist(timeline, None).unwrap();
    for chapter in [2, 0, 2] {
        let _ = project
            .add_chapter_playlist_entry(list, chapter, None)
            .unwrap();
    }
    let menu = project.add_menu(None).unwrap();
    project.menu_mut(menu).unwrap().buttons.clear();
    let entry = |entry| Link::ChapterPlaylist {
        id: list,
        entry: Some(entry),
    };
    for (row, link) in [entry(2), entry(0), Link::chapter_playlist(list)]
        .into_iter()
        .enumerate()
    {
        let rect = Rect {
            x: 100,
            y: [60, 160, 260][row],
            w: 200,
            h: 60,
        };
        let _ = project
            .add_button(menu, format!("{row}"), Some(rect), link)
            .unwrap();
    }
    project.chapter_playlist_mut(list).unwrap().end_action = Link::Menu {
        id: menu,
        button: None,
    };
    project.settings.first_play = entry(1);

    let model = disccraft_dvd::preview_model(&project).unwrap();
    let mut vm = Vm::start(&model).unwrap();
    // Title 2 is the chapter playlist, its programs the entries.
    let plays = |chapter| Location::Title { title: 2, chapter };
    assert_eq!(*vm.location(), plays(2));
    let menu_at = |button| Location::Menu { pgcn: 1, button };
    assert_eq!(*vm.finish_title().unwrap(), menu_at(1));
    assert_eq!(*vm.press(Key::Enter).unwrap(), plays(3));
    assert_eq!(*vm.finish_title().unwrap(), menu_at(1));
    vm.press(Key::Down).unwrap();
    assert_eq!(*vm.press(Key::Enter).unwrap(), plays(1));
    assert_eq!(*vm.finish_title().unwrap(), menu_at(1));
    vm.press(Key::Down).unwrap();
    vm.press(Key::Down).unwrap();
    assert_eq!(*vm.press(Key::Enter).unwrap(), plays(1));
}

/// M6.1648: a timeline that is a project playlist's item ends as an item at a chapter with an end action, as Encore's
/// DVD (docs/encore-behavior.md 9.149): the playlist goes on with its next item, without the chapter's end action and
/// override, whether the chapter ends there or the title plays on to its end; the timeline played by itself still goes
/// where the chapter's end action goes. On the disc the build writes and in the project's preview.
#[test]
fn a_playlists_timeline_ends_at_a_chapter_with_an_end_action() {
    let dir = TempDir::new("playlist-chapter-ends").unwrap();
    let clip = dir.path().join("clip.m2v");
    std::fs::write(&clip, b"not read").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    let video = project.add_asset(&clip).unwrap();
    let [a, b, c] = [0; 3].map(|_| project.add_timeline(video, None).unwrap());
    for seconds in [10, 20] {
        let at = Tick(254_016_000_000 * seconds);
        let _ = project.add_chapter(a, at, None).unwrap();
    }
    // A menu without buttons.
    let menu = project.add_menu(None).unwrap();
    {
        let second = &mut project.timeline_mut(a).unwrap().chapters[1];
        second.end_action = Link::Timeline { id: c, chapter: 0 };
        second.override_link = Some(Link::Menu {
            id: menu,
            button: None,
        });
    }
    for id in [a, b, c] {
        project.timeline_mut(id).unwrap().end_action = Link::Stop;
    }
    let list = project.add_playlist(None).unwrap();
    for item in [
        PlaylistItem::Timeline(a),
        PlaylistItem::Timeline(b),
        PlaylistItem::TimelineChapter { id: a, chapter: 2 },
    ] {
        let _ = project.add_playlist_entry(list, item, None).unwrap();
    }
    project.playlist_mut(list).unwrap().end_action = Link::Stop;
    let nav = disccraft_nav::compile(&project).unwrap();
    let title = |id| {
        let found = nav.titles.iter().find(|found| found.timeline == id);
        found.unwrap().title
    };
    let at = |id, chapter| Location::Title {
        title: title(id),
        chapter,
    };
    for on_disc in [false, true] {
        let played = |first_play: Link, keys: &[&str]| {
            let mut project = project.clone();
            project.settings.first_play = first_play;
            let model = if on_disc {
                disccraft_dvd::disc_model(&project)
            } else {
                disccraft_dvd::preview_model(&project)
            };
            let model = model.unwrap();
            let mut vm = Vm::start(&model).unwrap();
            let mut seen = vec![*vm.location()];
            for key in keys {
                // (Out of a title, the keys stop.)
                if !matches!(vm.location(), Location::Title { .. }) {
                    break;
                }
                let location = match *key {
                    "chapter ends" => vm.end_chapter(),
                    _ => vm.finish_title(),
                };
                seen.push(*location.unwrap());
            }
            seen
        };
        let playlist = Link::Playlist { id: list };
        assert_eq!(
            played(
                playlist.clone(),
                &["chapter ends", "chapter ends", "ends", "ends"]
            ),
            [at(a, 1), at(a, 2), at(b, 1), at(a, 3), Location::Stopped],
            "on the disc: {on_disc}"
        );
        assert_eq!(
            played(playlist, &["ends", "ends"]),
            [at(a, 1), at(b, 1), at(a, 3)],
            "on the disc: {on_disc}"
        );
        // By itself: the chapter's end action (and then its override, the menu).
        assert_eq!(
            played(
                Link::Timeline { id: a, chapter: 0 },
                &["chapter ends", "chapter ends", "ends"]
            ),
            [
                at(a, 1),
                at(a, 2),
                at(c, 1),
                Location::Menu { pgcn: 1, button: 0 }
            ],
            "on the disc: {on_disc}"
        );
    }
}

/// M6.1266: the projects put together at random send the Title button everywhere Encore's can go (M6.1265: a menu, a
/// timeline, a slideshow, a playlist, a chapter playlist, Stop) and link to entries of chapter playlists, so that the test
/// above plays them. M6.1274: their playlists play timelines from chapters and chapter playlists from entries too.
#[test]
fn random_projects_send_the_title_button_everywhere_it_can_go() {
    let files = (Path::new("clip.m2v"), Path::new("slide.png"));
    let mut kinds = std::collections::BTreeSet::new();
    let mut entries = 0;
    let (mut chapter_items, mut entry_items) = (0, 0);
    for seed in 1..=400_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let project = random_project(DiscKind::Dvd, files, Tick(254_016_000_000 * 10), &mut dice);
        let remote = &project.settings.title_remote;
        assert!(remote.suits_title_button(), "{remote:?}");
        kinds.insert(match remote {
            Link::Menu { .. } => "menu",
            Link::Timeline { .. } => "timeline",
            Link::Slideshow { .. } => "slideshow",
            Link::Playlist { .. } => "playlist",
            Link::ChapterPlaylist { .. } => "chapter playlist",
            Link::Stop => "stop",
            _ => "not set",
        });
        let text = described(&project);
        entries += text.matches("entry: Some(").count();
        for list in project.playlists.values() {
            for item in &list.items {
                match item {
                    PlaylistItem::TimelineChapter { .. } => chapter_items += 1,
                    PlaylistItem::ChapterPlaylistEntry { .. } => entry_items += 1,
                    _ => {}
                }
            }
        }
    }
    assert_eq!(kinds.len(), 7, "{kinds:?}");
    assert!(entries > 100, "{entries}");
    assert!(
        chapter_items > 100 && entry_items > 50,
        "{chapter_items} {entry_items}"
    );
}

/// M6.945: a program chain holds at most 128 commands. The hidden ones that find the last menu, the playlist that plays and
/// the override go on in further ones, and lead to the same places; a title with the most chapters, its playlist and
/// override checks and a parental level has no more either.
#[test]
fn a_disc_of_many_menus_playlists_and_overrides_keeps_to_128_commands_a_chain() {
    const MENUS: usize = 131;
    let dir = TempDir::new("many-menus").unwrap();
    let clip = dir.path().join("clip.m2v");
    std::fs::write(&clip, b"not read").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    let video = project.add_asset(&clip).unwrap();
    let titles = [(); 2].map(|()| project.add_timeline(video, None).unwrap());
    for id in titles {
        for chapter in 1..99 {
            let _ = project
                .add_chapter(id, Tick(254_016_000_000 * chapter), None)
                .unwrap();
        }
        let found = project.timeline_mut(id).unwrap();
        found.menu_remote = Link::LastMenu;
        found.end_action = Link::LastMenu;
        found.parental_level = Some(5);
        found.parental_alternative = Link::LastMenu;
    }
    let menus = [(); MENUS].map(|()| project.add_menu(None).unwrap());
    for (index, menu) in menus.iter().enumerate() {
        let playlist = project.add_playlist(None).unwrap();
        for title in titles {
            let _ = project
                .add_playlist_entry(playlist, PlaylistItem::Timeline(title), None)
                .unwrap();
        }
        project.playlists.get_mut(&playlist).unwrap().end_action = Link::LastMenu;
        project.menu_mut(*menu).unwrap().buttons.clear();
        let title = |chapter| Link::Timeline {
            id: titles[0],
            chapter,
        };
        let links = [title(98), Link::Playlist { id: playlist }, title(0)];
        for (row, link) in links.into_iter().enumerate() {
            let rect = Rect {
                x: 100,
                y: [60, 160, 260][row],
                w: 200,
                h: 60,
            };
            let _ = project
                .add_button(*menu, format!("{row}"), Some(rect), link)
                .unwrap();
        }
        // (Five further: every menu comes up once.)
        project.menu_mut(*menu).unwrap().buttons[2].override_link = Some(Link::Menu {
            id: menus[(index + 5) % MENUS],
            button: None,
        });
    }
    project.settings.first_play = Link::Menu {
        id: menus[0],
        button: None,
    };

    let nav = disccraft_nav::compile(&project).unwrap();
    let model = disccraft_dvd::preview_model(&project).unwrap();
    assert_eq!(
        disccraft_nav::MAX_PGC_COMMANDS,
        disccraft_ifo::MAX_PGC_COMMANDS
    );
    let most = |lists: &mut dyn Iterator<Item = usize>| lists.max().unwrap();
    let of_menus = most(&mut model.vmgm.iter().map(|pgc| pgc.pre.len() + pgc.post.len()));
    let of_titles = most(
        &mut model
            .titles
            .iter()
            .map(|pgc| pgc.pre.len() + pgc.post.len()),
    );
    assert_eq!((of_menus, of_titles <= 128), (128, true), "{of_titles}");

    let mut viewer = Viewer::start(&project);
    let mut vm = Vm::start(&model).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let step = |viewer: &mut Viewer<'_>, vm: &mut Vm<'_>, keys: &[&str]| {
        for key in keys {
            match *key {
                "enter" => {
                    vm.press(Key::Enter).unwrap();
                    viewer.enter();
                }
                "down" => {
                    vm.press(Key::Down).unwrap();
                    if let At::Menu(_, button) = &mut viewer.at {
                        *button += 1;
                    }
                }
                "menu" => {
                    vm.menu_key().unwrap();
                    viewer.menu_key();
                }
                _ => {
                    vm.finish_title().unwrap();
                    viewer.title_ends();
                }
            }
            viewer.steps = 0;
            assert_eq!(place(&project, &nav, *vm.location()), viewer.at, "{key}");
        }
    };
    for _ in 0..MENUS {
        if let At::Menu(menu, _) = viewer.at {
            seen.insert(menu);
        }
        // (M6.1670: the last menu comes back with the button pressed in it, so the playlist's button stays selected.)
        step(&mut viewer, &mut vm, &["enter", "menu"]);
        step(
            &mut viewer,
            &mut vm,
            &["down", "enter", "ends", "menu", "enter"],
        );
        step(&mut viewer, &mut vm, &["menu", "enter", "ends", "ends"]);
        step(&mut viewer, &mut vm, &["down", "enter", "ends"]);
    }
    assert_eq!(seen.len(), MENUS);
}
