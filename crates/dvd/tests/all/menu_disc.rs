use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use disccraft_dvd::build_video_ts;
use disccraft_project::{AudioTrack, Link, Project, Tick};
use disccraft_test_support::{ffmpeg, ffprobe, fixtures};
use disccraft_vm::{Key, Location, Vm, explore, load_video_ts};

const TICKS_PER_SECOND: i64 = 254_016_000_000;
static FIXTURE_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn builds_menu_disc() -> Result<(), Box<dyn Error>> {
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;

    let fixtures = fixtures();
    fs::create_dir_all(&fixtures)?;

    let m2v = fixtures.join("ntsc.m2v");
    let ac3 = fixtures.join("ntsc.ac3");

    // Fixtures generated on an earlier run are enough; ffmpeg is only needed to make them.
    if !m2v.is_file() || !ac3.is_file() {
        let Some(ffmpeg) = ffmpeg() else {
            println!("skipped: ffmpeg not found and no fixtures");
            return Ok(());
        };
        if !m2v.is_file() {
            create_m2v(&ffmpeg, &m2v)?;
        }
        if !ac3.is_file() {
            create_ac3(&ffmpeg, &ac3)?;
        }
    }
    let ffprobe = ffprobe();

    let project = build_project(&m2v, &ac3)?;
    let dir = temp_dir("menu_disc");
    let _ = fs::remove_dir_all(&dir);

    let result = run_menu_test(&project, &dir, ffprobe);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn run_menu_test(
    project: &Project,
    dir: &Path,
    ffprobe: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    build_video_ts(project, dir)?;
    let video_ts = dir.join("VIDEO_TS");
    for name in [
        "VIDEO_TS.IFO",
        "VIDEO_TS.BUP",
        "VIDEO_TS.VOB",
        "VTS_01_0.IFO",
        "VTS_01_1.VOB",
    ] {
        check_file(&video_ts.join(name))?;
    }
    // The external decoder check runs when ffprobe is installed.
    if let Some(ffprobe) = ffprobe {
        let codecs = probe_codecs(&ffprobe, &video_ts.join("VIDEO_TS.VOB"))?;
        expect_contains(&codecs, "mpeg2video")?;
        expect_contains(&codecs, "dvd_subtitle")?;
    }

    let model = load_video_ts(&video_ts)?;
    // The project preview's model (made without building) is the disc's: the same commands, buttons, routes and
    // titles (the chapter playlist and the root menu remote included).
    if disccraft_dvd::preview_model(project)? != model {
        return Err(format!(
            "preview model differs from the disc:
{:?}
{model:?}",
            disccraft_dvd::preview_model(project)?
        )
        .into());
    }
    let mut vm = Vm::start(&model)?;
    expect_location(vm.location(), &Location::Menu { pgcn: 1, button: 1 })?;
    // Each button plays its chapter; the end action returns to the menu.
    for chapter in 1..=3u16 {
        for _ in 1..chapter {
            vm.press(Key::Down)?;
        }
        let at = *vm.press(Key::Enter)?;
        expect_location(&at, &Location::Title { title: 1, chapter })?;
        let back = *vm.finish_title()?;
        let Location::Menu { pgcn: 1, .. } = back else {
            return Err(format!("expected menu 1 after chapter {chapter}, got {back:?}").into());
        };
        // Reset the selection to button 1 for the next round.
        while let Location::Menu { button, .. } = *vm.location() {
            if button == 1 {
                break;
            }
            vm.press(Key::Up)?;
        }
    }

    // MENU during the title runs the title set's root menu, which jumps back to the VMGM menu.
    if model
        .titles
        .first()
        .is_none_or(|title| title.menu_remote.is_empty())
    {
        return Err("the title set has no root menu".into());
    }
    let at = *vm.press(Key::Enter)?;
    expect_location(
        &at,
        &Location::Title {
            title: 1,
            chapter: 1,
        },
    )?;
    let back = *vm.menu_key()?;
    let Location::Menu { pgcn: 1, .. } = back else {
        return Err(format!("expected menu 1 after MENU, got {back:?}").into());
    };

    // The menu cell holds for 30 seconds, then the post command runs the end action.
    let vmgi = disccraft_ifo::read_vmgi(&fs::read(video_ts.join("VIDEO_TS.IFO"))?)?;
    let still = vmgi
        .menus
        .as_ref()
        .and_then(|menus| menus.pgcs.first())
        .and_then(|menu| menu.pgc.cells.first())
        .map(|cell| cell.still_time);
    if still != Some(30) {
        return Err(format!("menu still time: {still:?}").into());
    }
    let mut vm = Vm::start(&model)?;
    let ran_out = *vm.time_out_menu()?;
    expect_location(
        &ran_out,
        &Location::Title {
            title: 1,
            chapter: 1,
        },
    )?;

    // The chapter playlist (chapters 3, 1 of the main title) is title 2 in the same title set: the fourth
    // button jumps to it, its PGC lists the master's cells in that order, and its end action returns to the
    // menu.
    if vmgi.titles.len() != 2 {
        return Err(format!("expected 2 VMG titles, got {}", vmgi.titles.len()).into());
    }
    let second = vmgi.titles.get(1).ok_or("missing title 2")?;
    if second.vts != 1 || second.vts_ttn != 2 || second.chapters != 2 {
        return Err(format!("title 2 entry: {second:?}").into());
    }
    let vtsi = disccraft_ifo::read_vtsi(&fs::read(video_ts.join("VTS_01_0.IFO"))?)?;
    let playlist_pgc = vtsi.title_pgc(2).ok_or("missing playlist PGC")?;
    let order: Vec<u8> = playlist_pgc.cells.iter().map(|cell| cell.cell_id).collect();
    if order != vec![3, 1] {
        return Err(format!("playlist cell order: {order:?}").into());
    }
    if vtsi.tmaps.len() != 2 || vtsi.address_cells().len() != 3 {
        return Err("playlist TMAP or cell address table is off".into());
    }
    let mut vm = Vm::start(&model)?;
    for _ in 0..3 {
        let _ = vm.press(Key::Down)?;
    }
    let at = *vm.press(Key::Enter)?;
    expect_location(
        &at,
        &Location::Title {
            title: 2,
            chapter: 1,
        },
    )?;
    let after = *vm.finish_title()?;
    let Location::Menu { pgcn: 1, .. } = after else {
        return Err(format!("expected the menu after the chapter playlist, got {after:?}").into());
    };

    let report = explore(&model);
    let expected: std::collections::BTreeSet<(u8, u16)> =
        [(1, 1), (1, 2), (1, 3), (2, 1)].into_iter().collect();
    if report.chapters_reached != expected {
        return Err(format!("chapters reached: {:?}", report.chapters_reached).into());
    }
    if !report.dead_ends.is_empty() || !report.loops.is_empty() {
        return Err(format!("dead ends {:?}, loops {:?}", report.dead_ends, report.loops).into());
    }

    // The same disc with a parental level: a player with none set, or set as high, starts as before; one set
    // lower stops unless its viewer lets the level be raised. Every chapter is still reached.
    let mut rated = project.clone();
    rated.settings.parental_level = 6;
    let rated_dir = dir.join("rated");
    build_video_ts(&rated, &rated_dir)?;
    let model = load_video_ts(&rated_dir.join("VIDEO_TS"))?;
    if disccraft_dvd::preview_model(&rated)? != model {
        return Err("preview model of the rated disc differs from the disc".into());
    }
    let menu = Location::Menu { pgcn: 1, button: 1 };
    expect_location(Vm::start(&model)?.location(), &menu)?;
    expect_location(
        Vm::start_with_parental_level(&model, 6, false)?.location(),
        &menu,
    )?;
    expect_location(
        Vm::start_with_parental_level(&model, 5, false)?.location(),
        &Location::Stopped,
    )?;
    let mut vm = Vm::start_with_parental_level(&model, 5, true)?;
    expect_location(vm.location(), &menu)?;
    let at = *vm.press(Key::Enter)?;
    expect_location(
        &at,
        &Location::Title {
            title: 1,
            chapter: 1,
        },
    )?;
    let report = explore(&model);
    if report.chapters_reached != expected
        || !report.dead_ends.is_empty()
        || !report.loops.is_empty()
    {
        return Err(format!("rated disc: {report:?}").into());
    }
    Ok(())
}

fn expect_location(got: &Location, want: &Location) -> Result<(), Box<dyn Error>> {
    if got == want {
        Ok(())
    } else {
        Err(format!("expected {want:?}, got {got:?}").into())
    }
}

fn build_project(video: &Path, audio: &Path) -> Result<Project, Box<dyn Error>> {
    let mut project = Project::default();
    let v = project.add_asset(video)?;
    let a = project.add_asset(audio)?;
    let t = project.add_timeline(v, Some("Main".to_string()))?;
    project.add_chapter(t, Tick(5 * TICKS_PER_SECOND), None)?;
    project.add_chapter(t, Tick(10 * TICKS_PER_SECOND), None)?;
    let tl = project.timeline_mut(t).ok_or("timeline")?;
    tl.audio.push(AudioTrack {
        more: Vec::new(),
        asset: a,
        stream: 0,
        language: "ja".to_string(),
        start: 0,
        trim_start: 0,
        trim_end: None,
        end_gap: 0,
    });
    tl.end_action = Link::LastMenu;
    let menu = project.add_menu(Some("Main menu".to_string()))?;
    for (chapter, label) in ["Play", "Chapter 2", "Chapter 3"].into_iter().enumerate() {
        let chapter = u32::try_from(chapter)?;
        project.add_button(
            menu,
            label.to_string(),
            None,
            Link::Timeline { id: t, chapter },
        )?;
    }
    let highlights = project.add_chapter_playlist(t, Some("Highlights".to_string()))?;
    project.add_chapter_playlist_entry(highlights, 2, None)?;
    project.add_chapter_playlist_entry(highlights, 0, None)?;
    project
        .chapter_playlist_mut(highlights)
        .ok_or("chapter playlist")?
        .end_action = Link::LastMenu;
    project.add_button(
        menu,
        "Highlights".to_string(),
        None,
        Link::chapter_playlist(highlights),
    )?;
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    // After 30 seconds without a choice the menu plays the main title.
    let main_menu = project.menu_mut(menu).ok_or("menu")?;
    main_menu.end_action = Link::Timeline { id: t, chapter: 0 };
    main_menu.duration_seconds = Some(30);
    // The remote's MENU key during the title returns to the menu.
    project.timeline_mut(t).ok_or("timeline")?.menu_remote = Link::Menu {
        id: menu,
        button: None,
    };
    Ok(project)
}

fn probe_codecs(ffprobe: &Path, vob: &Path) -> Result<String, Box<dyn Error>> {
    let output = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(vob)
        .output()?;

    if !output.stderr.is_empty() {
        return Err(format!(
            "ffprobe stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    if !output.status.success() {
        return Err("ffprobe failed".into());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn create_m2v(ffmpeg: &Path, path: &Path) -> Result<(), Box<dyn Error>> {
    run_success(
        ffmpeg,
        &[
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=720x480:rate=30000/1001",
            "-t",
            "20",
            "-vf",
            "setfield=tff",
            "-c:v",
            "mpeg2video",
            "-pix_fmt",
            "yuv420p",
            "-b:v",
            "6000k",
            "-maxrate",
            "8000k",
            "-bufsize",
            "1835k",
            "-g",
            "15",
            "-bf",
            "2",
            "-flags",
            "+cgop+ilme+ildct",
            "-sc_threshold",
            "1000000000",
            "-aspect",
            "4:3",
            "-f",
            "mpeg2video",
        ],
        path,
    )
}

fn create_ac3(ffmpeg: &Path, path: &Path) -> Result<(), Box<dyn Error>> {
    run_success(
        ffmpeg,
        &[
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000",
            "-t",
            "20",
            "-ac",
            "2",
            "-c:a",
            "ac3",
            "-b:a",
            "192k",
        ],
        path,
    )
}

fn run_success(cmd: &Path, args: &[&str], output_path: &Path) -> Result<(), Box<dyn Error>> {
    // M9.172: made beside it and moved into place (a test of another file of this program may read it).
    let part = disccraft_test_support::temp_path(output_path);
    let output = Command::new(cmd).args(args).arg(&part).output()?;
    if !output.status.success() {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "{} failed: {}",
            cmd.display(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    disccraft_test_support::into_place(&part, output_path)?;
    Ok(())
}

fn temp_dir(name: &str) -> PathBuf {
    env::temp_dir().join(format!("disccraft-dvd-{}-{}", std::process::id(), name))
}

fn check_file(path: &Path) -> Result<(), Box<dyn Error>> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("missing file {}", path.display()).into())
    }
}

fn expect_contains(haystack: &str, needle: &str) -> Result<(), Box<dyn Error>> {
    if haystack.contains(needle) {
        Ok(())
    } else {
        Err(format!("expected {needle:?} in ffprobe output {haystack:?}").into())
    }
}

/// A small solid PNG (a slide).
fn solid_png(path: &Path, rgb: [u8; 3]) -> Result<(), Box<dyn Error>> {
    let file = std::io::BufWriter::new(fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, 64, 48);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let pixels: Vec<u8> = rgb.iter().copied().cycle().take(64 * 48 * 3).collect();
    writer.write_image_data(&pixels)?;
    Ok(())
}

/// Encore's "Create Subtitle" on a slide: the slideshow's title gets a subtitle stream showing the slide's name.
#[test]
fn a_slides_name_becomes_a_subtitle() -> Result<(), Box<dyn Error>> {
    let Some(ffprobe) = ffprobe() else {
        println!("skipped: ffprobe not found");
        return Ok(());
    };
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;
    let dir = temp_dir("slide_subtitle");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let red = dir.join("red.png");
    let blue = dir.join("blue.png");
    solid_png(&red, [200, 30, 30])?;
    solid_png(&blue, [30, 30, 200])?;

    let mut project = Project::default();
    let red = project.add_asset(&red)?;
    let blue = project.add_asset(&blue)?;
    let slides = project.add_slideshow(Some("Slides".to_string()))?;
    project.add_slide(slides, red, Tick(TICKS_PER_SECOND))?;
    project.add_slide(slides, blue, Tick(TICKS_PER_SECOND))?;
    project.settings.first_play = Link::Slideshow { id: slides };

    let result = (|| -> Result<(), Box<dyn Error>> {
        let plain = dir.join("plain");
        let _ = build_video_ts(&project, &plain)?;
        let streams = probe_codecs(&ffprobe, &plain.join("VIDEO_TS").join("VTS_01_1.VOB"))?;
        assert!(!streams.contains("dvd_subtitle"), "{streams}");

        project.set_slide_subtitle(slides, 1, true)?;
        let titled = dir.join("titled");
        let _ = build_video_ts(&project, &titled)?;
        let streams = probe_codecs(&ffprobe, &titled.join("VIDEO_TS").join("VTS_01_1.VOB"))?;
        expect_contains(&streams, "dvd_subtitle")
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// The project preview's model (made without building) is the built disc's, with a moving menu that loops a
/// counted number of times before its end action, a second menu, a slideshow and a chapter playlist.
#[test]
fn the_preview_model_is_the_discs() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures();
    let m2v = fixtures.join("ntsc.m2v");
    if !m2v.is_file() {
        println!("skipped: no fixtures");
        return Ok(());
    }
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;
    let dir = temp_dir("preview_model");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let wav = dir.join("song.wav");
    fs::write(&wav, silent_wav(48_000))?;
    let red = dir.join("red.png");
    let blue = dir.join("blue.png");
    solid_png(&red, [200, 30, 30])?;
    solid_png(&blue, [30, 30, 200])?;

    let mut project = Project::default();
    let video = project.add_asset(&m2v)?;
    let song = project.add_asset(&wav)?;
    let red = project.add_asset(&red)?;
    let blue = project.add_asset(&blue)?;
    let t = project.add_timeline(video, Some("Main".to_string()))?;
    project.add_chapter(t, Tick(5 * TICKS_PER_SECOND), None)?;
    project.timeline_mut(t).ok_or("timeline")?.end_action = Link::LastMenu;
    let slides = project.add_slideshow(Some("Slides".to_string()))?;
    project.add_slide(slides, red, Tick(TICKS_PER_SECOND))?;
    project.add_slide(slides, blue, Tick(TICKS_PER_SECOND))?;
    let highlights = project.add_chapter_playlist(t, Some("Highlights".to_string()))?;
    project.add_chapter_playlist_entry(highlights, 1, None)?;
    let top = project.add_menu(Some("Top".to_string()))?;
    let second = project.add_menu(Some("Second".to_string()))?;
    for (label, link) in [
        ("Play", Link::Timeline { id: t, chapter: 0 }),
        ("Slides", Link::Slideshow { id: slides }),
        ("Highlights", Link::chapter_playlist(highlights)),
        (
            "More",
            Link::Menu {
                id: second,
                button: None,
            },
        ),
    ] {
        project.add_button(top, label.to_string(), None, link)?;
    }
    project.add_button(
        second,
        "Back".to_string(),
        None,
        Link::Menu {
            id: top,
            button: Some(2),
        },
    )?;
    {
        let menu = project.menu_mut(top).ok_or("menu")?;
        // A moving menu (menu audio) played twice, then its end action. (A shorter one is on the disc twice in a row, and
        // played once.)
        menu.audio = Some(song);
        menu.duration_seconds = Some(10);
        menu.loops = Some(disccraft_project::MenuLoops::Times(1));
        menu.end_action = Link::Menu {
            id: second,
            button: None,
        };
    }
    project.settings.first_play = Link::Menu {
        id: top,
        button: None,
    };
    // M6.870: the Title Button comes to a button of the menu, not the menu's own.
    project.settings.title_remote = Link::Menu {
        id: top,
        button: Some(2),
    };

    let out = dir.join("out");
    let result = (|| -> Result<(), Box<dyn Error>> {
        build_video_ts(&project, &out)?;
        let model = load_video_ts(&out.join("VIDEO_TS"))?;
        let preview = disccraft_dvd::preview_model(&project)?;
        if preview != model {
            return Err(format!(
                "preview model differs from the disc:
{preview:?}
{model:?}"
            )
            .into());
        }
        // Titles: the timeline (2 chapters), the slideshow (a chapter a slide), the chapter playlist (1 entry).
        let chapters: Vec<u16> = model.titles.iter().map(|title| title.chapters).collect();
        if chapters != [2, 2, 1] {
            return Err(format!("unexpected titles: {:?}", model.titles).into());
        }
        let mut vm = Vm::start(&model)?;
        assert_eq!(*vm.location(), Location::Menu { pgcn: 1, button: 1 });
        assert_eq!(*vm.title_key()?, Location::Menu { pgcn: 1, button: 3 });
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// A still menu with audio becomes a looping clip with an LPCM stream, and the VMGI declares the menu audio. It is as
/// long as the audio, or as the menu's duration when it has one (M6.899: the duration was left out), and there as often as
/// makes ten seconds (M6.1179).
#[test]
fn builds_a_still_menu_with_audio() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures();
    let m2v = fixtures.join("ntsc.m2v");
    if !m2v.is_file() {
        println!("skipped: no fixtures");
        return Ok(());
    }
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;
    // One second of 48 kHz stereo silence keeps the debug-build encode short (the loop follows the audio).
    let dir = temp_dir("menu_audio");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let wav = dir.join("song.wav");
    fs::write(&wav, silent_wav(48_000))?;

    let mut project = Project::default();
    let video = project.add_asset(&m2v)?;
    let song = project.add_asset(&wav)?;
    let t = project.add_timeline(video, Some("Main".to_string()))?;
    let menu = project.add_menu(Some("Top".to_string()))?;
    project.add_button(
        menu,
        "Play".to_string(),
        None,
        Link::Timeline { id: t, chapter: 0 },
    )?;
    project.menu_mut(menu).ok_or("menu")?.audio = Some(song);
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };

    let out = dir.join("out");
    let result = (|| -> Result<(), Box<dyn Error>> {
        build_video_ts(&project, &out)?;
        let video_ts = out.join("VIDEO_TS");
        let vmgi = disccraft_ifo::read_vmgi(&fs::read(video_ts.join("VIDEO_TS.IFO"))?)?;
        let menus = vmgi.menus.ok_or("no menus")?;
        if menus.audio.is_none() {
            return Err("the VMGI declares no menu audio".into());
        }
        let pgc = &menus.pgcs.first().ok_or("no menu PGC")?.pgc;
        if pgc.audio_streams != 1 || pgc.cells.first().map(|cell| cell.still_time) != Some(0) {
            return Err(format!(
                "menu PGC: audio {} still {:?}",
                pgc.audio_streams,
                pgc.cells.first().map(|cell| cell.still_time)
            )
            .into());
        }
        // The menu VOB carries LPCM (private stream 1, sub-stream 0xA0).
        let vob = fs::read(video_ts.join("VIDEO_TS.VOB"))?;
        let lpcm = vob.windows(4).any(|w| w == [0x00, 0x00, 0x01, 0xBD])
            && vob.windows(1).any(|w| w == [0xA0]);
        if !lpcm {
            return Err("no LPCM packets in the menu VOB".into());
        }
        // The VM still shows the menu, and the preview's model is the disc's.
        let model = load_video_ts(&video_ts)?;
        let preview = disccraft_dvd::preview_model(&project)?;
        if preview != model {
            return Err(format!(
                "preview model differs from the disc:
{preview:?}
{model:?}"
            )
            .into());
        }
        let vm = Vm::start(&model)?;
        expect_location(vm.location(), &Location::Menu { pgcn: 1, button: 1 })?;
        // (The time is in decimal digits.)
        assert_eq!(pgc.playback_time.0[2], 0x10);
        project.menu_mut(menu).ok_or("menu")?.duration_seconds = Some(3);
        build_video_ts(&project, &out)?;
        let vmgi = disccraft_ifo::read_vmgi(&fs::read(video_ts.join("VIDEO_TS.IFO"))?)?;
        let menus = vmgi.menus.ok_or("no menus")?;
        let pgc = &menus.pgcs.first().ok_or("no menu PGC")?.pgc;
        assert_eq!((pgc.audio_streams, pgc.playback_time.0[2]), (1, 0x12));
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// M6.1657: the sound of a menu is made once: the next build uses it, and another project's menu of the same number with
/// another sound, in the same cache, has a file of its own (one menu's number named the file before).
#[test]
fn a_menus_sound_is_made_once() -> Result<(), Box<dyn Error>> {
    let dir = disccraft_test_support::TempDir::new("menu_sound_once")?;
    let video = dir.join("video.m2v");
    disccraft_test_support::made::video(&video)?;
    let cache = dir.join("cache");
    let sounds = || -> Result<Vec<(String, std::time::SystemTime)>, Box<dyn Error>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&cache)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".wav") {
                found.push((name, entry.metadata()?.modified()?));
            }
        }
        found.sort();
        Ok(found)
    };
    let project = |samples: u32| -> Result<Project, Box<dyn Error>> {
        let wav = dir.join(format!("song{samples}.wav"));
        if !wav.is_file() {
            fs::write(&wav, silent_wav(samples))?;
        }
        let mut project = Project::default();
        let video = project.add_asset(&video)?;
        let song = project.add_asset(&wav)?;
        let play = project.add_timeline(video, None)?;
        let menu = project.add_menu(None)?;
        let link = Link::Timeline {
            id: play,
            chapter: 0,
        };
        project.add_button(menu, "Play".to_string(), None, link)?;
        project.menu_mut(menu).ok_or("menu")?.audio = Some(song);
        project.settings.first_play = Link::Menu {
            id: menu,
            button: None,
        };
        Ok(project)
    };
    let build = |project: &Project, name: &str| {
        disccraft_dvd::build_video_ts_with(project, &dir.join(name), &cache, &mut |_, _| {})
    };
    let one = project(48_000)?;
    build(&one, "one")?;
    let made = sounds()?;
    // (As long as the loop, and as its whole pictures.)
    assert!(!made.is_empty());
    std::thread::sleep(std::time::Duration::from_millis(50));
    build(&one, "one")?;
    assert_eq!(sounds()?, made);
    build(&project(96_000)?, "two")?;
    let both = sounds()?;
    assert!(both.len() > made.len(), "{both:?}");
    assert!(made.iter().all(|sound| both.contains(sound)), "{both:?}");
    Ok(())
}

/// A 16:9 menu of 18 buttons or fewer has a second button group and subpicture stream for a 4:3 television's
/// letterboxed picture, as Encore writes one (BTN_MD `0x2120`, the PGC's letterbox stream); one of 19 keeps one
/// group (Encore turns the buttons past 18 into objects) (M6.437).
#[test]
fn a_wide_menu_has_letterbox_highlights() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures();
    let m2v = fixtures.join("ntsc.m2v");
    if !m2v.is_file() {
        println!("skipped: no fixtures");
        return Ok(());
    }
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;
    let dir = temp_dir("wide_menu");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;

    let mut project = Project::default();
    let video = project.add_asset(&m2v)?;
    let t = project.add_timeline(video, Some("Main".to_string()))?;
    let few = project.add_menu(Some("Few".to_string()))?;
    let many = project.add_menu(Some("Many".to_string()))?;
    for index in 0..3 {
        let play = Link::Timeline { id: t, chapter: 0 };
        project.add_button(few, format!("Play {index}"), None, play)?;
    }
    for index in 0..19u16 {
        let rect = disccraft_project::Rect {
            x: 60 + (index % 2) * 320,
            y: 40 + (index / 2) * 40,
            w: 280,
            h: 30,
        };
        let back = Link::Menu {
            id: few,
            button: None,
        };
        project.add_button(many, format!("Back {index}"), Some(rect), back)?;
    }
    for id in [few, many] {
        project.menu_mut(id).ok_or("menu")?.widescreen = true;
    }
    project.settings.first_play = Link::Menu {
        id: few,
        button: None,
    };

    let out = dir.join("out");
    let result = (|| -> Result<(), Box<dyn Error>> {
        build_video_ts(&project, &out)?;
        let video_ts = out.join("VIDEO_TS");
        let vmgi = disccraft_ifo::read_vmgi(&fs::read(video_ts.join("VIDEO_TS.IFO"))?)?;
        let vob = fs::read(video_ts.join("VIDEO_TS.VOB"))?;
        let mut menus = Vec::new();
        for entry in &vmgi.menus.ok_or("no menus")?.pgcs {
            let Some(cell) = entry.pgc.cells.first() else {
                continue;
            };
            let start = usize::try_from(cell.first_sector)? * 2048;
            let end = usize::try_from(cell.last_sector)? * 2048 + 2048;
            let nav = vob.get(start..start + 2048).ok_or("no NAV pack")?;
            let pci = nav.get(0x2D..0x2D + 979).ok_or("no PCI")?;
            let mode = u16::from_be_bytes([pci[0x6E], pci[0x6F]]);
            let count = pci[0x71];
            // Button 1's top line in each group (BTN_IT byte 3 and 4), and the sub streams in the VOB.
            let top = |entry: usize| {
                let b = &pci[0x8E + 18 * entry..];
                (u16::from(b[3] & 0x3F) << 4) | u16::from(b[4] >> 4)
            };
            let subs = sub_streams(vob.get(start..end).ok_or("menu VOB")?);
            menus.push((
                count,
                mode,
                entry.pgc.letterbox_subpictures,
                top(0),
                top(18),
                subs,
            ));
        }
        // Few: button 1 at line 120 (the automatic layout) is at line 60 + 90 letterboxed. Many: entry 19 is its
        // own button 19 (line 400), in the one group.
        let few = (3, 0x2120, true, 120, 150, vec![0x20, 0x21]);
        let many = (19, 0x1100, false, 40, 400, vec![0x20]);
        assert_eq!(menus, [few, many]);

        let model = load_video_ts(&video_ts)?;
        assert_eq!(disccraft_dvd::preview_model(&project)?, model);
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// M6.1301: menus of both aspect ratios. The first menu's (4:3) are in the VMGM, the 16:9 ones in title set 2's menus as
/// Encore puts them (`VTS_02_0.VOB`, its VTSM attributes 16:9 with the menus' sound), each at its own aspect ratio and
/// with its highlight's button groups for it (M6.1312); the
/// disc reads back as `disc_model` has it, passes the structural check, and plays: the first play into a 16:9 menu,
/// buttons between the domains (through hidden PGCs that select a stream or a button), the MENU key during a title of
/// set 1 and of set 2, the TITLE key, a title's end, the last menu and resuming. GPRM11 is 0 wherever the disc stops.
#[test]
fn menus_of_both_aspect_ratios_each_play_at_theirs() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures();
    let m2v = fixtures.join("ntsc.m2v");
    if !m2v.is_file() {
        println!("skipped: no fixtures");
        return Ok(());
    }
    let _guard = FIXTURE_LOCK.lock().map_err(|_| "fixture lock poisoned")?;
    let dir = temp_dir("both_aspects");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let wav = dir.join("song.wav");
    fs::write(&wav, silent_wav(48_000))?;

    let mut project = Project::default();
    let video = project.add_asset(&m2v)?;
    let song = project.add_asset(&wav)?;
    let first = project.add_timeline(video, Some("First".to_string()))?;
    let second = project.add_timeline(video, Some("Second".to_string()))?;
    project.add_chapter(second, Tick(5 * TICKS_PER_SECOND), None)?;
    let four = project.add_menu(Some("Four".to_string()))?;
    let wide = project.add_menu(Some("Wide".to_string()))?;
    let other = project.add_menu(Some("Other".to_string()))?;
    let to = |id, button| Link::Menu { id, button };
    for (label, link) in [
        (
            "Second",
            Link::Timeline {
                id: second,
                chapter: 0,
            },
        ),
        ("Wide", to(wide, None)),
        ("Other", to(other, Some(1))),
    ] {
        project.add_button(four, label.to_string(), None, link)?;
    }
    for (label, link) in [
        (
            "First",
            Link::Timeline {
                id: first,
                chapter: 0,
            },
        ),
        ("Four", to(four, Some(1))),
        ("Other", to(other, None)),
        ("Last", Link::LastMenu),
        ("Resume", Link::Resume),
    ] {
        project.add_button(wide, label.to_string(), None, link)?;
    }
    for (label, link) in [
        ("Back", to(wide, None)),
        (
            "Chapter",
            Link::Timeline {
                id: second,
                chapter: 1,
            },
        ),
    ] {
        project.add_button(other, label.to_string(), None, link)?;
    }
    {
        // Its first button selects the audio track (a hidden PGC), the menu has sound (LPCM in the title set's menus).
        let menu = project.menu_mut(wide).ok_or("menu")?;
        menu.widescreen = true;
        menu.audio = Some(song);
        menu.buttons[0].audio = Some(0);
    }
    project.menu_mut(other).ok_or("menu")?.widescreen = true;
    for (id, end, remote) in [
        (first, to(wide, None), to(other, None)),
        (second, Link::LastMenu, to(wide, None)),
    ] {
        let timeline = project.timeline_mut(id).ok_or("timeline")?;
        timeline.end_action = end;
        timeline.menu_remote = remote;
    }
    project.settings.first_play = to(wide, None);
    project.settings.title_remote = to(other, None);

    let out = dir.join("out");
    let result = (|| -> Result<(), Box<dyn Error>> {
        build_video_ts(&project, &out)?;
        let video_ts = out.join("VIDEO_TS");
        let attrs = |name: &str, at: usize| -> Result<Vec<u8>, Box<dyn Error>> {
            let data = fs::read(video_ts.join(name))?;
            Ok(data.get(at..at + 2).ok_or("short IFO")?.to_vec())
        };
        // The VMGM 4:3; as Encore, the 16:9 menus in set 2's menus, with one audio and one subpicture stream; set 1 has
        // its root menu alone.
        assert_eq!(attrs("VIDEO_TS.IFO", 0x100)?, [0x43, 0x00]);
        assert_eq!(attrs("VTS_02_0.IFO", 0x100)?, [0x4E, 0x00]);
        assert_eq!(attrs("VTS_02_0.IFO", 0x102)?, [0x00, 0x01]);
        assert_eq!(attrs("VTS_02_0.IFO", 0x154)?, [0x00, 0x01]);
        assert_eq!(attrs("VIDEO_TS.IFO", 0x102)?, [0x00, 0x00]);
        assert!(video_ts.join("VTS_02_0.VOB").is_file());
        assert!(!video_ts.join("VTS_01_0.VOB").exists());
        // Each menu's video at its own aspect ratio (the sequence header's aspect ratio code: 2 is 4:3, 3 is 16:9).
        let aspects = |name: &str| -> Result<Vec<u8>, Box<dyn Error>> {
            let data = fs::read(video_ts.join(name))?;
            let mut found = Vec::new();
            for at in data
                .windows(8)
                .enumerate()
                .filter_map(|(at, bytes)| bytes.starts_with(&[0, 0, 1, 0xB3]).then_some(at))
            {
                let code = data.get(at + 7).ok_or("short header")? >> 4;
                if !found.contains(&code) {
                    found.push(code);
                }
            }
            Ok(found)
        };
        assert_eq!(aspects("VIDEO_TS.VOB")?, [2]);
        assert_eq!(aspects("VTS_02_0.VOB")?, [3]);
        // M6.1312: the 4:3 menu's highlight has one button group for a normal (4:3) picture, as Encore writes it (BTN_MD
        // `0x1000`; it was `0x1100`, wide); the 16:9 menus' are for wide and letterbox (`0x2120`).
        let modes = |name: &str| -> Result<Vec<u16>, Box<dyn Error>> {
            let data = fs::read(video_ts.join(name))?;
            let mut found = Vec::new();
            for sector in data.as_chunks::<2048>().0 {
                let pci = &sector[0x2D..0x2D + 979];
                if sector[0x26..0x2A] != [0, 0, 1, 0xBF] || pci[0x60..0x62] == [0, 0] {
                    continue;
                }
                let mode = u16::from_be_bytes([pci[0x6E], pci[0x6F]]);
                if !found.contains(&mode) {
                    found.push(mode);
                }
            }
            Ok(found)
        };
        assert_eq!(modes("VIDEO_TS.VOB")?, [0x1000]);
        assert_eq!(modes("VTS_02_0.VOB")?, [0x2120]);

        let model = load_video_ts(&video_ts)?;
        let disc = disccraft_dvd::disc_model(&project)?;
        if disc != model {
            return Err(format!(
                "disc model differs from the disc:
{disc:?}
{model:?}"
            )
            .into());
        }
        assert_ne!(disccraft_dvd::preview_model(&project)?, model);
        let report = disccraft_vm::verify_disc(&out);
        assert_eq!(report.errors(), 0, "{:?}", report.lines(&out));

        let mut vm = Vm::start(&model)?;
        let wide_at = |button| Location::VtsMenu {
            vts: 2,
            pgcn: 2,
            button,
        };
        let other_at = |button| Location::VtsMenu {
            vts: 2,
            pgcn: 3,
            button,
        };
        let four_at = |button| Location::Menu { pgcn: 1, button };
        let title = |title, chapter| Location::Title { title, chapter };
        let check = |vm: &Vm, want: Location| -> Result<(), Box<dyn Error>> {
            expect_location(vm.location(), &want)?;
            assert_eq!(vm.gprm(11), Some(0), "GPRM11 at {want:?}");
            Ok(())
        };
        // Presses Down or Up until `button` is highlighted, then Enter.
        let enter = |vm: &mut Vm, button: u8| -> Result<(), Box<dyn Error>> {
            for _ in 0..8 {
                let on = match *vm.location() {
                    Location::Menu { button, .. } | Location::VtsMenu { button, .. } => button,
                    _ => return Err(format!("not in a menu: {:?}", vm.location()).into()),
                };
                if on == button {
                    vm.press(Key::Enter)?;
                    return Ok(());
                }
                vm.press(if on < button { Key::Down } else { Key::Up })?;
            }
            Err(format!("button {button} not reached: {:?}", vm.location()).into())
        };
        // The first play into the 16:9 menu; its first button selects the track and plays the first title.
        check(&vm, wide_at(1))?;
        enter(&mut vm, 1)?;
        check(&vm, title(1, 1))?;
        // The MENU key during set 1's title: its menu remote (the other 16:9 menu), and back.
        vm.menu_key()?;
        check(&vm, other_at(1))?;
        vm.menu_key()?;
        check(&vm, title(1, 1))?;
        // Its end: the 16:9 menu; to the 4:3 menu's second button.
        vm.finish_title()?;
        check(&vm, wide_at(1))?;
        enter(&mut vm, 2)?;
        check(&vm, four_at(2))?;
        // The TITLE key: the other 16:9 menu; the second chapter of the second title.
        vm.title_key()?;
        check(&vm, other_at(1))?;
        enter(&mut vm, 2)?;
        check(&vm, title(2, 2))?;
        // The MENU key during set 2's title: the 16:9 menu; Resume goes back.
        vm.menu_key()?;
        check(&vm, wide_at(1))?;
        enter(&mut vm, 5)?;
        check(&vm, title(2, 2))?;
        // Its end: the last menu (the 16:9 one), on the button pressed there (M6.1670: Resume, as Encore's last menu keeps
        // it); its Last button is that menu again, on that button.
        vm.finish_title()?;
        check(&vm, wide_at(5))?;
        enter(&mut vm, 4)?;
        check(&vm, wide_at(4))?;
        // The 4:3 menu to the other 16:9 menu's second button, and from there back to the 16:9 menu.
        enter(&mut vm, 2)?;
        check(&vm, four_at(2))?;
        enter(&mut vm, 3)?;
        check(&vm, other_at(2))?;
        enter(&mut vm, 1)?;
        check(&vm, wide_at(1))?;
        // The 4:3 menu, the second title, whose end is the last menu: the 4:3 one.
        enter(&mut vm, 2)?;
        check(&vm, four_at(2))?;
        enter(&mut vm, 1)?;
        check(&vm, title(2, 1))?;
        vm.finish_title()?;
        check(&vm, four_at(1))?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// The private stream 1 sub streams in a run of VOB sectors, in order of first appearance.
fn sub_streams(sectors: &[u8]) -> Vec<u8> {
    let mut found = Vec::new();
    for sector in sectors.as_chunks::<2048>().0 {
        if sector.get(14..18) != Some(&[0, 0, 1, 0xBD][..]) {
            continue;
        }
        let Some(&header) = sector.get(22) else {
            continue;
        };
        if let Some(&sub) = sector.get(23 + usize::from(header))
            && !found.contains(&sub)
        {
            found.push(sub);
        }
    }
    found
}

/// A 16-bit stereo 48 kHz WAV of `frames` silent sample frames.
fn silent_wav(frames: u32) -> Vec<u8> {
    let data = frames * 4;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&192_000u32.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.resize(out.len() + data as usize, 0);
    out
}
