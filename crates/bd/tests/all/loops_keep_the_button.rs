//! M6.1547: a Blu-ray menu that plays again and again keeps the button the viewer is on, as Encore's do. A menu of one page
//! leaves it to the player: its interactive graphics name no default button, so the player keeps the one it has selected
//! (PSR 10), and its movie object selects a button only as the menu is entered. The interpreter (`preview.open` of a built
//! disc, `check-disc`) went back to the first button.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::short_loops::numbered_wav;
use disccraft_bd::build_bdmv;
use disccraft_mpeg2venc::Frame420;
use disccraft_project::{
    AssetId, BdCodec, BdVideo, DiscKind, Link, MenuBackground, MenuId, MenuLoops, Project, Tick,
};
use disccraft_test_support::TempDir;
use disccraft_transcode::{TranscodeOptions, encode_frames};
use disccraft_vm::{BdLocation, BdVm, Key, load_bdmv};
use std::path::{Path, PathBuf};

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// Two seconds of grey, and of a sound.
fn files(dir: &Path) -> (PathBuf, PathBuf) {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![90; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let video = encode_frames(
        60,
        &mut |take| (0..60).try_for_each(|at| take(at, &frame)),
        None,
        &TranscodeOptions::default(),
    )
    .unwrap();
    let (film, sound) = (dir.join("film.m2v"), dir.join("sound.wav"));
    std::fs::write(&film, video).unwrap();
    std::fs::write(&sound, numbered_wav(2 * 48_000)).unwrap();
    (film, sound)
}

/// What the menu of [`disc`] is.
#[derive(Clone, Copy, Debug)]
struct Kind {
    video: BdVideo,
    codec: BdCodec,
    loops: MenuLoops,
    loop_point: bool,
    /// Moving pictures; else a still picture with a sound.
    moves: bool,
    /// It has a second page.
    pages: bool,
}

/// A Blu-ray whose menu has three buttons (the second its default one) and a title that goes back to its last menu; with
/// a second menu, whose buttons lead to the first: to its own choice, and to its third button.
fn disc(dir: &Path, (film, sound): (&Path, &Path), kind: Kind) -> (Project, MenuId) {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = kind.video;
    project.settings.bd_codec = kind.codec;
    let film: AssetId = project.add_asset(film).unwrap();
    let sound = project.add_asset(sound).unwrap();
    let title = project.add_timeline(film, None).unwrap();
    project.timeline_mut(title).unwrap().end_action = Link::LastMenu;
    let play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    let top = project.add_menu(Some("Top".to_string())).unwrap();
    let page = kind.pages.then(|| project.add_menu_page(top).unwrap());
    let other = project.add_menu(Some("Other".to_string())).unwrap();
    for menu in [Some(top), page].into_iter().flatten() {
        project.menu_mut(menu).unwrap().buttons.clear();
        for name in ["One", "Two", "Three"] {
            let _ = project.add_button(menu, name.to_string(), None, play.clone());
        }
        let found = project.menu_mut(menu).unwrap();
        found.default_button = 1;
        if kind.moves {
            found.background = MenuBackground::Video {
                asset: film,
                seconds: 2,
                layers: None,
            };
        }
        found.audio = Some(sound);
        found.loops = Some(kind.loops);
        found.loop_point = kind.loop_point.then_some(Tick(TICKS_PER_SECOND));
        if kind.loops != MenuLoops::Forever {
            found.end_action = play.clone();
        }
    }
    project.menu_mut(other).unwrap().buttons.clear();
    for button in [None, Some(2)] {
        let to = Link::Menu { id: top, button };
        let _ = project.add_button(other, "To".to_string(), None, to);
    }
    project.settings.first_play = Link::Menu {
        id: top,
        button: None,
    };
    project.settings.title_remote = Link::Menu {
        id: other,
        button: None,
    };
    build_bdmv(&project, dir).unwrap();
    (project, top)
}

/// The number (from 1) of the button on screen, as the remote's number keys name it, and its page.
fn button(vm: &BdVm<'_>) -> (u8, u16) {
    let (menu, view) = vm.menu().expect("no menu");
    let page = &menu.pages[usize::from(view.page)];
    let found = page.buttons.iter().find(|button| button.id == view.button);
    (view.page, found.expect("no button").numeric_value)
}

const SD: Kind = Kind {
    video: BdVideo::Sd,
    codec: BdCodec::Auto,
    loops: MenuLoops::Forever,
    loop_point: false,
    moves: true,
    pages: false,
};
const HD: Kind = Kind {
    video: BdVideo::Hd1080p23,
    ..SD
};

#[test]
fn a_menu_that_plays_again_keeps_the_viewers_button() {
    let dir = TempDir::new("loops-keep-the-button").unwrap();
    let (film, sound) = files(&dir);
    let kinds = [
        SD,
        Kind {
            loop_point: true,
            ..SD
        },
        // (More plays than one clip has in a row, so the movie object plays it again.)
        Kind {
            loops: MenuLoops::Times(200),
            ..SD
        },
        Kind { moves: false, ..SD },
        Kind { pages: true, ..SD },
        HD,
        Kind {
            loop_point: true,
            loops: MenuLoops::Times(200),
            ..HD
        },
        Kind { moves: false, ..HD },
        Kind { pages: true, ..HD },
    ];
    for (number, kind) in kinds.into_iter().enumerate() {
        let out = dir.join(format!("disc{number}"));
        let _ = disc(&out, (&film, &sound), kind);
        let read = load_bdmv(&out).unwrap();
        let mut vm = BdVm::start(&read).unwrap();
        let first = vm.state().location;
        let (page, default) = button(&vm);
        assert_eq!(default, 2, "{kind:?}");
        let on = |vm: &BdVm<'_>, wanted: u16, what: &str| {
            assert_eq!(button(vm), (page, wanted), "{what}: {kind:?}");
        };
        let is_menu = |vm: &BdVm<'_>| match (vm.state().location, first) {
            (BdLocation::Playing { playlist: now, .. }, BdLocation::Playing { playlist, .. }) => {
                now == playlist
            }
            _ => false,
        };
        // Down to the third, and around to the first: each stays over the plays.
        for wanted in [3, 1] {
            while button(&vm).1 != wanted {
                vm.press(Key::Down).unwrap();
            }
            vm.finish().unwrap();
            assert!(is_menu(&vm), "{kind:?}");
            on(&vm, wanted, "played again");
        }
        // Come into again: its own choice (a menu's pages come back to the button that left them), and the link's.
        vm.press(Key::Enter).unwrap();
        assert!(vm.menu().is_none(), "{kind:?}");
        vm.finish().unwrap();
        on(&vm, if kind.pages { 1 } else { 2 }, "after the title");
        vm.top_menu().unwrap();
        vm.press(Key::Enter).unwrap();
        on(&vm, 2, "linked to");
        vm.finish().unwrap();
        on(&vm, 2, "linked to, played again");
        vm.top_menu().unwrap();
        vm.press(Key::Down).unwrap();
        vm.press(Key::Enter).unwrap();
        on(&vm, 3, "linked to its third");
        vm.finish().unwrap();
        on(&vm, 3, "linked to its third, played again");
    }
}

/// A time stamp (90 kHz) of a PES packet's header.
fn stamp(five: &[u8]) -> u64 {
    let part = |at: usize| u64::from(five[at]);
    (part(0) >> 1 & 7) << 30 | part(1) << 22 | (part(2) >> 1) << 15 | part(3) << 7 | part(4) >> 1
}

/// The packets of `clip`, a PID's that start a PES packet: the number, the clock as it arrives (27 MHz, the clip's own),
/// and the decoding time.
pub(crate) fn starts(clip: &[u8], pid: u16) -> Vec<(usize, i64, i64)> {
    let mut found = Vec::new();
    let mut ahead = None;
    for (number, packet) in clip.as_chunks::<192>().0.iter().enumerate() {
        let arrives = u32::from_be_bytes([packet[0], packet[1], packet[2], packet[3]]);
        let arrives = i64::from(arrives & 0x3FFF_FFFF);
        let ts = &packet[4..];
        let own = u16::from(ts[1] & 0x1F) << 8 | u16::from(ts[2]);
        // The first clock reference says what the arrival times count from.
        if ahead.is_none() && ts[3] & 0x20 != 0 && ts[4] >= 7 && ts[5] & 0x10 != 0 {
            let base = u64::from(ts[6]) << 25
                | u64::from(ts[7]) << 17
                | u64::from(ts[8]) << 9
                | u64::from(ts[9]) << 1
                | u64::from(ts[10] >> 7);
            ahead = Some(base as i64 * 300 - arrives);
        }
        if own != pid || ts[1] & 0x40 == 0 {
            continue;
        }
        let payload = if ts[3] & 0x20 == 0 {
            4
        } else {
            5 + usize::from(ts[4])
        };
        let header = &ts[payload..];
        let at = if header[7] & 0x40 == 0 { 9 } else { 14 };
        let decoded = stamp(&header[at..at + 5]) as i64 * 300;
        found.push((number, arrives + ahead.unwrap(), decoded));
    }
    found
}

/// M6.1549: a menu's later plays start from a mark in its clip (its loop point), and a player reads the clip from that
/// picture's entry point on: the display set for it is there after that, whole, each part of it before it is decoded. (It was
/// before the picture's first packet, up to a second: from the second play on the menu had no buttons.)
#[test]
fn a_player_that_starts_at_the_loop_point_has_the_buttons() {
    let dir = TempDir::new("loops-have-the-buttons").unwrap();
    let (film, sound) = files(&dir);
    let sd = Kind {
        loop_point: true,
        ..SD
    };
    let hd = Kind {
        loop_point: true,
        ..HD
    };
    let kinds = [
        sd,
        Kind { pages: true, ..sd },
        // (Without a loop point: the rows after the first start in the clip.)
        Kind {
            loops: MenuLoops::Times(200),
            ..SD
        },
        hd,
        Kind { pages: true, ..hd },
        Kind {
            codec: BdCodec::Mpeg2,
            ..hd
        },
        Kind {
            video: BdVideo::Hd1080i59,
            codec: BdCodec::H264,
            ..hd
        },
    ];
    for (number, kind) in kinds.into_iter().enumerate() {
        let out = dir.join(format!("disc{number}"));
        let _ = disc(&out, (&film, &sound), kind);
        let bdmv = out.join("BDMV");
        let read = |name: &str| std::fs::read(bdmv.join(name)).unwrap();
        // The menu's clip: the one with a second mark.
        let (name, mark) = (0..9)
            .filter_map(|playlist| {
                let list = std::fs::read(bdmv.join(format!("PLAYLIST/{playlist:05}.mpls"))).ok()?;
                let list = disccraft_bdmv::mpls::read_mpls(&list).unwrap();
                let name = String::from_utf8(list.items[0].clip.to_vec()).unwrap();
                Some((name, list.marks.get(1)?.time))
            })
            .next()
            .unwrap_or_else(|| panic!("{kind:?}: no mark"));
        let clip = read(&format!("STREAM/{name}.m2ts"));
        let info = disccraft_bdmv::clpi::read_clpi(&read(&format!("CLIPINF/{name}.clpi"))).unwrap();
        let away = |entry: &&disccraft_bdmv::clpi::EpEntry| (entry.pts / 2).abs_diff(mark.into());
        let entry = info.ep_map.iter().min_by_key(away).unwrap();
        let entry = entry.spn as usize;
        let video = starts(&clip, 0x1011);
        assert!(video.iter().any(|(at, ..)| *at == entry), "{kind:?}");

        let sets = |from: usize| {
            let stream = disccraft_m2tsmux::pes_payloads(&clip[from * 192..], 0x1400).unwrap();
            let stream = stream.concat();
            (
                disccraft_pgs::read::interactive_compositions(&stream).unwrap(),
                disccraft_pgs::read::objects(&stream),
            )
        };
        let (whole, objects) = sets(0);
        assert_eq!(whole.len(), 2, "{kind:?}");
        let (after, there) = sets(entry);
        assert_eq!(after.len(), 1, "{kind:?}: the player has no buttons");
        assert_eq!(after[0].pages, whole[0].pages, "{kind:?}");
        assert_eq!(objects.len() % there.len(), 0, "{kind:?}");
        assert!(!there.is_empty(), "{kind:?}");
        for (at, arrives, decoded) in starts(&clip, 0x1400) {
            assert!(arrives < decoded, "{kind:?}: packet {at} is late");
        }

        // `check-disc` finds nothing wrong, and says so of a clip whose graphics are only before the mark.
        let told = || {
            let report = disccraft_vm::verify_disc(&out);
            let told = report.problems.into_iter();
            told.map(|problem| (problem.kind, problem.object))
                .collect::<Vec<_>>()
        };
        assert!(told().is_empty(), "{kind:?}: {:?}", told());
        let mut without = clip.clone();
        for packet in without[entry * 192..].as_chunks_mut::<192>().0 {
            if packet[5] & 0x1F == 0x14 && packet[6] == 0 {
                (packet[5], packet[6]) = (packet[5] | 0x1F, 0xFF);
            }
        }
        std::fs::write(bdmv.join(format!("STREAM/{name}.m2ts")), without).unwrap();
        let told = told();
        assert_eq!(told.len(), 1, "{kind:?}: {told:?}");
        assert_eq!(told[0].1, "interactive graphics", "{kind:?}");
    }
}
