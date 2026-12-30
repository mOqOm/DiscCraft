//! M6.430 check: the menu of a Blu-ray DiscCraft builds (two buttons to two chapters, and a third to another title)
//! is imported into a DVD project as a menu with the same buttons, at the same places, highlighted by the shapes of
//! their selected pictures, linked to the same chapters of timelines of the same playlists (the main one, imported
//! before, used again). The video is made with ffmpeg; without it the test is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_engine::Session;
use disccraft_project::{
    AudioTrack, DiscKind, GraphicKind, Link, Menu, MenuBackground, MenuId, MenuLoops, Project,
    Rect, SubtitleDefault, SubtitleTrack, Tick, TimelineId, UserOp,
};
use disccraft_test_support::ffmpeg;
use serde_json::json;
use std::path::Path;
use std::process::Command;

/// Ticks of one NTSC frame.
const FRAME: i64 = 8_475_667_200;

fn video(ffmpeg: &Path, out: &Path, seconds: u32) {
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=720x480:rate=30000/1001")
        .args(["-t", &seconds.to_string(), "-vf", "setdar=16/9"])
        .args([
            "-c:v",
            "mpeg2video",
            "-b:v",
            "1500k",
            "-maxrate",
            "6M",
            "-bufsize",
            "1835k",
        ])
        // Closed GOPs: the MPEG-2 goes on the DVD as it is, and a DVD chapter starts only at a closed GOP.
        .args([
            "-g",
            "15",
            "-bf",
            "0",
            "-flags",
            "+cgop",
            "-sc_threshold",
            "1000000000",
        ])
        .args(["-pix_fmt", "yuv420p", "-f", "mpeg2video"])
        .arg(out)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg could not make {}", out.display());
}

#[test]
fn a_blu_rays_menu_becomes_a_dvd_menu() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = std::env::temp_dir().join(format!("disccraft-bluray-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (main_video, extra_video) = (dir.join("main.m2v"), dir.join("extra.m2v"));
    video(&ffmpeg, &main_video, 6);
    video(&ffmpeg, &extra_video, 3);

    // The Blu-ray: a menu of three buttons (main title, its chapter 2 at 3 s, the extra title).
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.widescreen = true;
    let main_asset = p.add_asset(&main_video).unwrap();
    let main = p
        .add_timeline(main_asset, Some("Main".to_string()))
        .unwrap();
    p.add_chapter(main, Tick(90 * FRAME), None).unwrap();
    let extra_asset = p.add_asset(&extra_video).unwrap();
    let extra = p
        .add_timeline(extra_asset, Some("Extra".to_string()))
        .unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    let rects = [
        Rect {
            x: 100,
            y: 300,
            w: 160,
            h: 40,
        },
        Rect {
            x: 300,
            y: 300,
            w: 160,
            h: 40,
        },
        Rect {
            x: 500,
            y: 300,
            w: 160,
            h: 40,
        },
    ];
    for (label, rect, link) in [
        (
            "Play",
            rects[0],
            Link::Timeline {
                id: main,
                chapter: 0,
            },
        ),
        (
            "Scene 2",
            rects[1],
            Link::Timeline {
                id: main,
                chapter: 1,
            },
        ),
        (
            "Extra",
            rects[2],
            Link::Timeline {
                id: extra,
                chapter: 0,
            },
        ),
    ] {
        p.add_button(menu, label.to_string(), Some(rect), link)
            .unwrap();
    }
    for timeline in [main, extra] {
        p.timeline_mut(timeline).unwrap().end_action = Link::Menu {
            id: menu,
            button: None,
        };
    }
    p.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    let disc = dir.join("disc");
    build(
        &p,
        &BuildOptions {
            output: OutputKind::Folder,
            path: disc.clone(),
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        },
    )
    .unwrap();

    // The DVD project: the main title imported first, then the disc's menu.
    let mut session = Session::new();
    session
        .execute("disc.setAspect", &json!({"aspect": "16:9"}))
        .unwrap();
    let path = disc.to_string_lossy().into_owned();
    let imported = session
        .execute("timeline.importBluray", &json!({ "path": path }))
        .unwrap();
    let main_timeline = imported["timeline"].as_u64().unwrap();
    let made = session
        .execute("menu.importBluray", &json!({ "path": path }))
        .unwrap();
    assert_eq!(made["buttons"], 3, "{made}");
    let timelines: Vec<u64> = made["timelines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap())
        .collect();
    assert_eq!(timelines.len(), 2, "{made}");
    assert!(
        timelines.contains(&main_timeline),
        "the main title is used again: {made}"
    );
    let extra_timeline = *timelines.iter().find(|id| **id != main_timeline).unwrap();

    let menu_id = disccraft_project::MenuId(made["menu"].as_u64().unwrap());
    let dvd_menu = session.project.menu(menu_id).unwrap().clone();
    let links: Vec<Link> = dvd_menu
        .buttons
        .iter()
        .map(|button| button.link.clone())
        .collect();
    assert_eq!(
        links,
        [
            Link::Timeline {
                id: TimelineId(main_timeline),
                chapter: 0
            },
            Link::Timeline {
                id: TimelineId(main_timeline),
                chapter: 1
            },
            Link::Timeline {
                id: TimelineId(extra_timeline),
                chapter: 0
            },
        ]
    );
    // The same places (an SD Blu-ray's menu is the DVD's size), each highlighted by a shape of its own.
    for (button, rect) in dvd_menu.buttons.iter().zip(rects) {
        assert!(
            button.rect.x.abs_diff(rect.x) <= 2 && button.rect.y.abs_diff(rect.y) <= 2,
            "{:?} for {rect:?}",
            button.rect
        );
        assert!(button.subpicture.is_some(), "{button:?}");
    }
    // The disc's menu is a still one, of which the picture comes in (M6.1025).
    assert!(matches!(dvd_menu.background, MenuBackground::Image { .. }));
    // The disc starts with it, and the imported titles go back to it.
    let to_menu = Link::Menu {
        id: menu_id,
        button: None,
    };
    assert_eq!(session.project.settings.first_play, to_menu);
    assert_eq!(
        session
            .project
            .timeline(TimelineId(extra_timeline))
            .unwrap()
            .end_action,
        to_menu
    );
    let check = session.execute("project.check", &json!({})).unwrap();
    assert_eq!(check["errors"], 0, "{check}");

    // A folder that is not a Blu-ray: an error.
    assert!(
        session
            .execute(
                "menu.importBluray",
                &json!({ "path": dir.join("cache").to_string_lossy() })
            )
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Builds `project` as a Blu-ray folder `dir/disc`.
fn build_disc(project: &Project, dir: &Path) -> std::path::PathBuf {
    let disc = dir.join("disc");
    build(
        project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: disc.clone(),
            cache: Some(dir.join("cache")),
            audio_language: None,
            project_cache: None,
        },
    )
    .unwrap();
    disc
}

/// M6.1024: a button to another menu is left out (that menu's loop became a timeline, as a film), one whose link is
/// reached through a transition plays the transition and then the film (the menu came after the transition), and a
/// title that goes on to another one does so on the new disc.
#[test]
fn the_buttons_go_where_the_discs_buttons_go() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-ways").unwrap();
    let dir = dir.path();
    let (main_video, extra_video, way_video) = (
        dir.join("main.m2v"),
        dir.join("extra.m2v"),
        dir.join("way.m2v"),
    );
    video(&ffmpeg, &main_video, 6);
    video(&ffmpeg, &extra_video, 3);
    video(&ffmpeg, &way_video, 1);

    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.widescreen = true;
    let main_asset = p.add_asset(&main_video).unwrap();
    let main = p
        .add_timeline(main_asset, Some("Main".to_string()))
        .unwrap();
    p.add_chapter(main, Tick(90 * FRAME), None).unwrap();
    let extra_asset = p.add_asset(&extra_video).unwrap();
    let extra = p
        .add_timeline(extra_asset, Some("Extra".to_string()))
        .unwrap();
    let way = p.add_asset(&way_video).unwrap();
    let top = p.add_menu(Some("Top".to_string())).unwrap();
    let scenes = p.add_menu(Some("Scenes".to_string())).unwrap();
    for menu in [top, scenes] {
        p.menu_mut(menu).unwrap().buttons.clear();
    }
    let to_menu = |id| Link::Menu { id, button: None };
    let to_title = |id, chapter| Link::Timeline { id, chapter };
    for (menu, label, link) in [
        (top, "Play", to_title(main, 0)),
        (top, "Scenes", to_menu(scenes)),
        (top, "Extra", to_title(extra, 0)),
        (scenes, "Scene 2", to_title(main, 1)),
    ] {
        p.add_button(menu, label.to_string(), None, link).unwrap();
    }
    p.menu_mut(top).unwrap().buttons[0].transition = Some(way);
    p.timeline_mut(main).unwrap().end_action = to_menu(top);
    p.timeline_mut(extra).unwrap().end_action = to_title(main, 1);
    p.settings.first_play = to_menu(top);
    let disc = build_disc(&p, dir);

    let mut session = Session::new();
    session
        .execute("disc.setAspect", &json!({"aspect": "16:9"}))
        .unwrap();
    let made = session
        .execute(
            "menu.importBluray",
            &json!({ "path": disc.to_string_lossy() }),
        )
        .unwrap();
    assert_eq!(made["buttons"], 2, "{made}");
    assert_eq!(made["leftOut"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(made["timelines"].as_array().unwrap().len(), 3, "{made}");
    let project = &session.project;
    let menu_id = disccraft_project::MenuId(made["menu"].as_u64().unwrap());
    let menu = project.menu(menu_id).unwrap();
    let seconds = |id: TimelineId| {
        let asset = project.timeline(id).unwrap().video;
        let asset = &project.assets[&asset];
        disccraft_transcode::probe_seconds(Path::new(&asset.path)).unwrap()
    };
    let after = |link: &Link| match link {
        Link::Timeline { id, chapter } => (
            seconds(*id).round() as u32,
            *chapter,
            project.timeline(*id).unwrap().end_action.clone(),
        ),
        other => panic!("{other:?}"),
    };
    // Play: the transition, the film from its start, the menu.
    let (length, chapter, next) = after(&menu.buttons[0].link);
    assert_eq!((length, chapter), (1, 0));
    let (length, chapter, next) = after(&next);
    assert_eq!((length, chapter, next), (6, 0, to_menu(menu_id)));
    // Extra: the extra title, the film from its chapter 2.
    let (length, chapter, next) = after(&menu.buttons[1].link);
    assert_eq!((length, chapter), (3, 0));
    let (length, chapter, next) = after(&next);
    assert_eq!((length, chapter, next), (6, 1, to_menu(menu_id)));
    assert!(
        menu.buttons
            .iter()
            .all(|button| button.override_link.is_none())
    );
}

/// A Blu-ray project of a 16:9 film of 6 seconds and a menu without buttons, which comes up first and after the film.
fn film(ffmpeg: &Path, dir: &Path) -> (Project, TimelineId, MenuId) {
    let path = dir.join("film.m2v");
    video(ffmpeg, &path, 6);
    let mut p = Project::default();
    p.settings.kind = DiscKind::BluRay;
    p.settings.widescreen = true;
    let asset = p.add_asset(&path).unwrap();
    let film = p.add_timeline(asset, Some("Film".to_string())).unwrap();
    let menu = p.add_menu(Some("Top".to_string())).unwrap();
    p.menu_mut(menu).unwrap().buttons.clear();
    let to_menu = Link::Menu {
        id: menu,
        button: None,
    };
    p.timeline_mut(film).unwrap().end_action = to_menu.clone();
    p.settings.first_play = to_menu;
    (p, film, menu)
}

/// The menu made of the one on the disc of `p`, in a DVD project: with the answer of the import, the project's
/// session and the menu. M6.1447: a disc that plays nothing before its menu gives the same when what it plays before
/// the menu is asked for too.
fn imported(p: &Project, dir: &Path) -> (serde_json::Value, Session, Menu) {
    let disc = build_disc(p, dir);
    let import = |before_menu: bool| {
        let mut session = Session::new();
        let made = session
            .execute(
                "menu.importBluray",
                &json!({ "path": disc.to_string_lossy(), "beforeMenu": before_menu }),
            )
            .unwrap();
        let id = MenuId(made["menu"].as_u64().unwrap());
        let menu = session.project.menu(id).unwrap().clone();
        (made, session, menu)
    };
    let (made, session, menu) = import(false);
    let (also, other, same) = import(true);
    let _ = std::fs::remove_dir_all(&disc);
    assert_eq!(also["beforeMenu"], json!([]), "{also}");
    assert_eq!(made["timelines"], also["timelines"], "{also}");
    let buttons = |menu: &Menu| -> Vec<_> {
        let buttons = menu.buttons.iter();
        let kept = buttons.map(|button| {
            (
                button.rect,
                button.link.clone(),
                button.audio,
                button.subtitle,
            )
        });
        kept.collect()
    };
    assert_eq!(buttons(&menu), buttons(&same));
    let start = |session: &Session| {
        let settings = &session.project.settings;
        let kept = (&settings.first_play, &settings.first_play_override);
        (
            kept.0.clone(),
            kept.1.clone(),
            settings.audio_default,
            settings.subtitle_default,
        )
    };
    assert_eq!(start(&session), start(&other));
    (made, session, menu)
}

/// A PNG's size and its pixels as RGBA.
fn picture(path: &str) -> ((u32, u32), Vec<[u8; 4]>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    let pixels = data[..info.buffer_size()]
        .chunks_exact(info.color_type.samples())
        .map(|pixel| [pixel[0], pixel[1], pixel[2], *pixel.get(3).unwrap_or(&255)])
        .collect();
    ((info.width, info.height), pixels)
}

/// M6.1025: a still menu comes in as its picture, with its time and what follows it (it was a video of one second played
/// for ever, with sound or not), a moving one plays as often as the disc plays it and again from its loop point, and an
/// SD menu of a 16:9 disc is 16:9 (it was 4:3). M6.1180: the disc has the short loop several times in a row in its clip;
/// the menu that comes in is the one play (it was all of them, played once).
#[test]
fn a_still_menu_is_still_and_a_moving_one_plays_as_often_as_on_the_disc() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-still").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    let to_film = Link::Timeline {
        id: film,
        chapter: 0,
    };
    p.add_button(menu, "Play".to_string(), None, to_film.clone())
        .unwrap();
    {
        let still = p.menu_mut(menu).unwrap();
        still.background = MenuBackground::Color {
            color: [200, 60, 30],
        };
        still.duration_seconds = Some(9);
        still.end_action = to_film.clone();
    }
    let (made, session, still) = imported(&p, dir);
    let MenuBackground::Image { asset, .. } = still.background else {
        panic!("{made}: {:?}", still.background);
    };
    let (size, pixels) = picture(&session.project.assets[&asset].path);
    assert_eq!(size, (720, 480));
    for (channel, wanted) in pixels[720 * 20 + 20].into_iter().zip([200u8, 60, 30, 255]) {
        assert!(channel.abs_diff(wanted) <= 4, "{:?}", pixels[720 * 20 + 20]);
    }
    assert!(still.widescreen && still.audio.is_none(), "{still:?}");
    let to_new_film = Link::Timeline {
        id: TimelineId(made["timelines"][0].as_u64().unwrap()),
        chapter: 0,
    };
    assert_eq!(
        (still.duration_seconds, &still.end_action),
        (Some(9), &to_new_film)
    );

    // The film as the menu's moving background, three plays, the second and the third from 1 second on.
    let film_asset = p.timeline(film).unwrap().video;
    {
        let moving = p.menu_mut(menu).unwrap();
        moving.background = MenuBackground::Video {
            asset: film_asset,
            seconds: 4,
            layers: None,
        };
        moving.duration_seconds = None;
        // (M6.1668: the count is the plays after the first.)
        moving.loops = Some(MenuLoops::Times(2));
        moving.loop_point = Some(Tick(30 * FRAME));
    }
    let (made, _, moving) = imported(&p, dir);
    assert!(
        matches!(moving.background, MenuBackground::Video { seconds: 4, .. }),
        "{made}: {:?}",
        moving.background
    );
    assert!(moving.widescreen, "{moving:?}");
    assert_eq!(moving.loops, Some(MenuLoops::Times(2)));
    assert_eq!(moving.loop_point, Some(Tick(30 * FRAME)));
    assert!(
        matches!(moving.end_action, Link::Timeline { chapter: 0, .. }),
        "{:?}",
        moving.end_action
    );

    // One that plays for ever has nothing after it.
    {
        let endless = p.menu_mut(menu).unwrap();
        endless.loops = Some(MenuLoops::Forever);
        endless.loop_point = None;
        endless.end_action = Link::NotSet;
    }
    let (_, _, endless) = imported(&p, dir);
    assert_eq!(
        (endless.loops, endless.loop_point, endless.end_action),
        (Some(MenuLoops::Forever), None, Link::NotSet)
    );
}

/// M6.1025: the lettering of a menu that is in its buttons' pictures and not in its video (a menu of several pages, as
/// a Blu-ray has it) comes in as a picture over the background; it was missing. What the page shows of the buttons that
/// are left out (to the next page) does not.
#[test]
fn the_lettering_in_the_buttons_pictures_comes_in() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-lettering").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    let page = p.add_menu_page(menu).unwrap();
    p.menu_mut(page).unwrap().buttons.clear();
    let to_film = Link::Timeline {
        id: film,
        chapter: 0,
    };
    let to_page = |id| Link::Menu { id, button: None };
    let (play, more) = (
        Rect {
            x: 100,
            y: 120,
            w: 200,
            h: 60,
        },
        Rect {
            x: 400,
            y: 320,
            w: 200,
            h: 60,
        },
    );
    for (menu, label, rect, link) in [
        (menu, "PLAY", play, to_film.clone()),
        (menu, "MORE", more, to_page(page)),
        (page, "FILM", play, to_film),
        (page, "BACK", more, to_page(menu)),
    ] {
        p.add_button(menu, label.to_string(), Some(rect), link)
            .unwrap();
    }
    let (made, session, menu) = imported(&p, dir);
    assert_eq!(made["buttons"], 1, "{made}");
    let [graphic] = menu.graphics.as_slice() else {
        panic!("{made}: {:?}", menu.graphics);
    };
    let GraphicKind::Image { asset } = graphic.kind else {
        panic!("{graphic:?}");
    };
    assert_eq!((graphic.rect.w, graphic.rect.h), (720, 480));
    let (size, pixels) = picture(&session.project.assets[&asset].path);
    assert_eq!(size, (720, 480));
    let opaque = |rect: Rect| {
        let (x, y) = (usize::from(rect.x), usize::from(rect.y));
        (y..y + usize::from(rect.h))
            .flat_map(|y| &pixels[y * 720 + x..y * 720 + x + usize::from(rect.w)])
            .filter(|pixel| pixel[3] > 200)
            .count()
    };
    let (lettering, left_out) = (opaque(play), opaque(more));
    assert!(lettering > 100 && left_out == 0, "{lettering} {left_out}");
}

/// M6.1026: the sound and the subtitles a button chooses as it plays the film are the imported button's; the choice was
/// dropped, and every button played the first sound without a word about subtitles. One that acts when it is selected
/// (Auto Activate) does so, too.
#[test]
fn a_button_keeps_the_sound_and_the_subtitles_it_chooses() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-streams").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    for (index, language) in ["ja", "en", "fr"].into_iter().enumerate() {
        let path = dir.join(format!("{language}.ac3"));
        let ok = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency={}:r=48000", 300 + 200 * index))
            .args(["-t", "6", "-ac", "2", "-c:a", "ac3", "-b:a", "192k"])
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let asset = p.add_asset(&path).unwrap();
        p.timeline_mut(film).unwrap().audio.push(AudioTrack {
            language: language.to_string(),
            ..AudioTrack::of(asset)
        });
    }
    for language in ["en", "ja"] {
        let path = dir.join(format!("{language}.srt"));
        std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
        let asset = p.add_asset(&path).unwrap();
        p.timeline_mut(film).unwrap().subtitles.push(SubtitleTrack {
            asset,
            stream: 0,
            language: language.to_string(),
            group: 0,
            spans: Vec::new(),
        });
    }
    let wanted = [
        (None, SubtitleDefault::NoChange),
        (Some(1), SubtitleDefault::Off),
        (Some(2), SubtitleDefault::Stream(2)),
        (Some(3), SubtitleDefault::NoChange),
        (None, SubtitleDefault::Stream(1)),
    ];
    for (audio, subtitle) in wanted {
        let link = Link::Timeline {
            id: film,
            chapter: 0,
        };
        let index = p.add_button(menu, String::new(), None, link).unwrap();
        let button = &mut p.menu_mut(menu).unwrap().buttons[index];
        (button.audio, button.subtitle) = (audio, subtitle);
        button.auto_activate = index == 2;
    }
    // What the disc chooses before its menu is not the buttons'. M6.1447: it is the project's (it was dropped, and the
    // buttons that choose nothing played the first sound).
    p.settings.audio_default = Some(3);
    p.settings.subtitle_default = SubtitleDefault::Stream(2);
    let (made, session, menu) = imported(&p, dir);
    let found: Vec<_> = menu
        .buttons
        .iter()
        .map(|button| (button.audio, button.subtitle))
        .collect();
    assert_eq!(found, wanted, "{made}");
    let settings = &session.project.settings;
    assert_eq!(
        (settings.audio_default, settings.subtitle_default),
        (Some(3), SubtitleDefault::Stream(2)),
        "{made}"
    );
    let auto = menu.buttons.iter().map(|button| button.auto_activate);
    assert_eq!(auto.collect::<Vec<_>>(), [false, false, true, false, false]);
}

/// M6.1103: the streams that a disc lists and that hold nothing become no tracks, and the buttons behind them keep to the
/// streams they choose: each chose the next one. However the film comes in: with the menu, before it with its streams taken
/// out afterwards (as the window does), and in a project opened since.
#[test]
fn a_button_keeps_its_stream_when_one_before_it_holds_nothing() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-nothing").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    for (index, (language, codec)) in [("ja", "dts"), ("en", "ac3"), ("fr", "dts"), ("de", "ac3")]
        .into_iter()
        .enumerate()
    {
        let path = dir.join(format!("{language}.{codec}"));
        let coding: &[&str] = match codec {
            "dts" => &["-c:a", "dca", "-strict", "-2", "-b:a", "768k"],
            _ => &["-c:a", "ac3", "-b:a", "192k"],
        };
        let ok = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency={}:r=48000", 300 + 200 * index))
            .args(["-t", "6", "-ac", "2"])
            .args(coding)
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let asset = p.add_asset(&path).unwrap();
        p.timeline_mut(film).unwrap().audio.push(AudioTrack {
            language: language.to_string(),
            ..AudioTrack::of(asset)
        });
    }
    for language in ["ja", "en", "fr"] {
        let path = dir.join(format!("{language}.srt"));
        std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
        let asset = p.add_asset(&path).unwrap();
        p.timeline_mut(film).unwrap().subtitles.push(SubtitleTrack {
            asset,
            stream: 0,
            language: language.to_string(),
            group: 0,
            spans: Vec::new(),
        });
    }
    let chosen = [
        (Some(1), SubtitleDefault::Stream(1)),
        (Some(2), SubtitleDefault::Stream(2)),
        (Some(3), SubtitleDefault::Stream(3)),
        (Some(4), SubtitleDefault::Off),
    ];
    for (audio, subtitle) in chosen {
        let link = Link::Timeline {
            id: film,
            chapter: 0,
        };
        let index = p.add_button(menu, String::new(), None, link).unwrap();
        let button = &mut p.menu_mut(menu).unwrap().buttons[index];
        (button.audio, button.subtitle) = (audio, subtitle);
    }
    let disc = build_disc(&p, dir);
    // The disc's Japanese sound and subtitles: their packets are filling now (PID 0x1FFF).
    let mut emptied = 0;
    for clip in std::fs::read_dir(disc.join("BDMV/STREAM")).unwrap() {
        let clip = clip.unwrap().path();
        let mut bytes = std::fs::read(&clip).unwrap();
        for packet in bytes.as_chunks_mut::<192>().0 {
            let pid = u16::from_be_bytes([packet[5] & 0x1F, packet[6]]);
            if matches!(pid, 0x1100 | 0x1200) {
                packet[5] |= 0x1F;
                packet[6] = 0xFF;
                emptied += 1;
            }
        }
        std::fs::write(&clip, bytes).unwrap();
    }
    assert!(emptied > 100, "{emptied}");

    let wanted = [
        (None, SubtitleDefault::NoChange),
        (Some(1), SubtitleDefault::Stream(1)),
        (Some(2), SubtitleDefault::Stream(2)),
        (Some(3), SubtitleDefault::Off),
    ];
    let path = json!({ "path": disc.to_string_lossy() });
    let later = json!({ "path": disc.to_string_lossy(), "subtitlesLater": true });
    let menu_of = |made: serde_json::Value| MenuId(made["menu"].as_u64().unwrap());
    let found = |session: &Session, menu: MenuId| -> Vec<(Option<u8>, SubtitleDefault)> {
        let buttons = &session.project.menu(menu).unwrap().buttons;
        let chosen = buttons.iter().map(|button| (button.audio, button.subtitle));
        chosen.collect()
    };
    let tracks = |session: &Session| -> (Vec<String>, Vec<String>) {
        let film = session.project.timelines.values().next().unwrap();
        let sounds = film.audio.iter().map(|track| track.language.clone());
        let subtitles = film.subtitles.iter().map(|track| track.language.clone());
        (sounds.collect(), subtitles.collect())
    };

    // All at once.
    let mut session = Session::new();
    let menu = menu_of(session.execute("menu.importBluray", &path).unwrap());
    let (sounds, subtitles) = tracks(&session);
    assert_eq!(sounds, ["en", "fr", "de"]);
    assert_eq!(subtitles, ["en", "fr"]);
    assert_eq!(found(&session, menu), wanted);

    // The film, its menu, and then the streams taken out of the disc.
    let mut session = Session::new();
    let made = session.execute("timeline.importBluray", &later).unwrap();
    let menu = menu_of(session.execute("menu.importBluray", &later).unwrap());
    let jobs = made["subtitleJobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 5);
    let mut laid = 0;
    for job in jobs {
        if disccraft_engine::take_bluray_subtitle(job, &|| true).is_ok() {
            let job = json!({ "job": job });
            let _ = session.execute("timeline.addBluraySubtitle", &job).unwrap();
            laid += 1;
        }
    }
    assert_eq!((laid, tracks(&session).0.len()), (3, 3));
    assert_eq!(found(&session, menu), wanted);

    // In a project that was saved, and opened again.
    let mut session = Session::of(session.project.clone(), None);
    let menu = menu_of(session.execute("menu.importBluray", &path).unwrap());
    assert_eq!(found(&session, menu), wanted);
}

/// M6.1447: what a disc plays before its menu (a warning that cannot be skipped, a logo) comes in when it is asked for:
/// as timelines that the disc plays first, one after another, and then the menu, the warning with the operations the
/// disc prohibits on it. Without the asking the disc starts with the menu, as before. Either way the sound the disc
/// chooses before its menu is the project's. A disc that goes round without a menu is an error, not a wait.
#[test]
fn what_the_disc_plays_before_its_menu_comes_in_first() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-before").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    for (index, language) in ["ja", "en"].into_iter().enumerate() {
        let path = dir.join(format!("{language}.ac3"));
        let ok = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency={}:r=48000", 300 + 200 * index))
            .args(["-t", "6", "-ac", "2", "-c:a", "ac3", "-b:a", "192k"])
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let asset = p.add_asset(&path).unwrap();
        p.timeline_mut(film).unwrap().audio.push(AudioTrack {
            language: language.to_string(),
            ..AudioTrack::of(asset)
        });
    }
    let to_film = Link::Timeline {
        id: film,
        chapter: 0,
    };
    p.add_button(menu, "Play".to_string(), None, to_film)
        .unwrap();
    let mut first = Vec::new();
    for name in ["warning", "logo"] {
        let path = dir.join(format!("{name}.m2v"));
        video(&ffmpeg, &path, 1);
        let asset = p.add_asset(&path).unwrap();
        first.push(p.add_timeline(asset, Some(name.to_string())).unwrap());
    }
    let (warning, logo) = (first[0], first[1]);
    let to_menu = Link::Menu {
        id: menu,
        button: None,
    };
    let skipping = vec![
        UserOp::NextChapter,
        UserOp::FastForward,
        UserOp::TitleMenu,
        UserOp::RootMenu,
    ];
    {
        let warning = p.timeline_mut(warning).unwrap();
        warning.prohibited_ops = skipping.clone();
        warning.end_action = Link::Timeline {
            id: logo,
            chapter: 0,
        };
    }
    p.timeline_mut(logo).unwrap().end_action = to_menu.clone();
    p.settings.first_play = Link::Timeline {
        id: warning,
        chapter: 0,
    };
    p.settings.audio_default = Some(2);
    let disc = build_disc(&p, dir);
    let path = disc.to_string_lossy().into_owned();
    let seconds = |session: &Session, id: TimelineId| {
        let asset = session.project.timeline(id).unwrap().video;
        let asset = &session.project.assets[&asset];
        disccraft_transcode::probe_seconds(Path::new(&asset.path))
            .unwrap()
            .round() as u32
    };

    // Not asked for: the menu first, as before; the disc's sound is the project's.
    let mut session = Session::new();
    let made = session
        .execute("menu.importBluray", &json!({ "path": path }))
        .unwrap();
    let menu_id = MenuId(made["menu"].as_u64().unwrap());
    let new_menu = Link::Menu {
        id: menu_id,
        button: None,
    };
    assert_eq!(made["beforeMenu"], json!([]), "{made}");
    assert_eq!(made["timelines"].as_array().unwrap().len(), 1, "{made}");
    assert_eq!(session.project.settings.first_play, new_menu);
    assert_eq!(session.project.settings.audio_default, Some(2));

    // Asked for: the warning, the logo, then the menu.
    let mut session = Session::new();
    let made = session
        .execute(
            "menu.importBluray",
            &json!({ "path": path, "beforeMenu": true }),
        )
        .unwrap();
    let menu_id = MenuId(made["menu"].as_u64().unwrap());
    let new_menu = Link::Menu {
        id: menu_id,
        button: None,
    };
    let before: Vec<TimelineId> = made["beforeMenu"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| TimelineId(id.as_u64().unwrap()))
        .collect();
    let [new_warning, new_logo] = before[..] else {
        panic!("{made}");
    };
    assert_eq!(made["timelines"].as_array().unwrap().len(), 3, "{made}");
    let project = &session.project;
    assert_eq!(
        project.settings.first_play,
        Link::Timeline {
            id: new_warning,
            chapter: 0
        }
    );
    assert_eq!(project.settings.first_play_override, None);
    assert_eq!(project.settings.audio_default, Some(2));
    let found = project.timeline(new_warning).unwrap();
    assert_eq!(
        found.end_action,
        Link::Timeline {
            id: new_logo,
            chapter: 0
        }
    );
    assert_eq!(found.prohibited_ops, skipping);
    let found = project.timeline(new_logo).unwrap();
    assert_eq!(found.end_action, new_menu);
    assert!(
        found.prohibited_ops.is_empty(),
        "{:?}",
        found.prohibited_ops
    );
    assert_eq!(
        (seconds(&session, new_warning), seconds(&session, new_logo)),
        (1, 1)
    );
    let menu = session.project.menu(menu_id).unwrap();
    let Link::Timeline { id: new_film, .. } = menu.buttons[0].link else {
        panic!("{:?}", menu.buttons[0].link);
    };
    assert_eq!(seconds(&session, new_film), 6);
    assert_eq!(
        session.project.timeline(new_film).unwrap().end_action,
        new_menu
    );
    let check = session.execute("project.check", &json!({})).unwrap();
    assert_eq!(check["errors"], 0, "{check}");

    // A disc that goes from the warning to the logo and back for ever.
    p.timeline_mut(logo).unwrap().end_action = Link::Timeline {
        id: warning,
        chapter: 0,
    };
    let _ = std::fs::remove_dir_all(&disc);
    let disc = build_disc(&p, dir);
    let mut session = Session::new();
    let error = session
        .execute(
            "menu.importBluray",
            &json!({ "path": disc.to_string_lossy(), "beforeMenu": true }),
        )
        .unwrap_err();
    assert!(error.contains("no menu"), "{error}");
}

/// M6.1527: the pop-up menu of a title the disc's menu plays is named among what the import leaves out (only the first
/// menu is made, M6.430, and the title's timeline has no pop-up menu: nothing said so); a title without one leaves nothing
/// of the sort out.
#[test]
fn a_titles_pop_up_menu_is_named_as_left_out() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-popup").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    let to_film = Link::Timeline {
        id: film,
        chapter: 0,
    };
    p.add_button(menu, "Play".to_string(), None, to_film)
        .unwrap();
    let popups = |made: &serde_json::Value| -> Vec<String> {
        let left_out = made["leftOut"].as_array().unwrap().iter();
        let named = left_out.filter_map(serde_json::Value::as_str);
        let said = format!(" ({})", disccraft_engine::POPUP_NOT_MADE);
        named
            .filter(|text| text.ends_with(said.as_str()))
            .map(str::to_owned)
            .collect()
    };
    let (made, _, _) = imported(&p, dir);
    assert_eq!(popups(&made), Vec::<String>::new(), "{made}");

    let popup = p.add_menu(Some("Pop-up".to_string())).unwrap();
    p.menu_mut(popup).unwrap().buttons.clear();
    p.menu_mut(popup).unwrap().popup = true;
    let to_menu = Link::Menu {
        id: menu,
        button: None,
    };
    p.add_button(popup, "Top".to_string(), None, to_menu)
        .unwrap();
    p.timeline_mut(film).unwrap().popup_menu = Link::Menu {
        id: popup,
        button: None,
    };
    let (made, session, _) = imported(&p, dir);
    let said = popups(&made);
    assert_eq!(said.len(), 1, "{made}");
    assert!(said[0].starts_with("playlist 0000"), "{made}");
    // The film came in, without a pop-up menu.
    let films: Vec<_> = made["timelines"].as_array().unwrap().iter().collect();
    assert_eq!(films.len(), 1, "{made}");
    let found = session
        .project
        .timeline(TimelineId(films[0].as_u64().unwrap()))
        .unwrap();
    assert_eq!(found.popup_menu, Link::NotSet);
}

/// M6.1662: the menu of a disc that prohibits selecting its buttons (a menu's **User Operations**, or the disc's) comes in
/// with its buttons, as the disc's buttons go. Since M6.1657 the disc's prohibitions hold in the virtual player the import
/// asks where each button goes, and Enter did nothing there: the import found no button that played anything and refused
/// the menu ("no button of the disc's menu plays anything a DVD can carry").
#[test]
fn a_menu_that_prohibits_selecting_its_buttons_comes_in_with_them() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("bluray-menu-prohibits").unwrap();
    let dir = dir.path();
    let (mut p, film, menu) = film(&ffmpeg, dir);
    let to_film = Link::Timeline {
        id: film,
        chapter: 0,
    };
    p.add_button(menu, "Play".to_string(), None, to_film)
        .unwrap();
    let mut wrong = Vec::new();
    for (name, on_the_disc) in [("menu", false), ("disc", true)] {
        let mut p = p.clone();
        let prohibited = vec![UserOp::ButtonSelect, UserOp::TitleMenu, UserOp::RootMenu];
        if on_the_disc {
            p.settings.prohibited_ops = prohibited;
        } else {
            p.menu_mut(menu).unwrap().prohibited_ops = prohibited;
        }
        let disc = build_disc(&p, dir);
        let mut session = Session::new();
        let made = session.execute(
            "menu.importBluray",
            &json!({ "path": disc.to_string_lossy() }),
        );
        let _ = std::fs::remove_dir_all(&disc);
        let made = match made {
            Ok(made) => made,
            Err(error) => {
                wrong.push(format!("{name}: {error}"));
                continue;
            }
        };
        let id = MenuId(made["menu"].as_u64().unwrap());
        let links: Vec<_> = session
            .project
            .menu(id)
            .unwrap()
            .buttons
            .iter()
            .map(|button| button.link.clone())
            .collect();
        match links.as_slice() {
            [Link::Timeline { chapter: 0, .. }] => {}
            other => wrong.push(format!("{name}: {other:?} ({made})")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
