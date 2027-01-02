//! M6.804: a moving menu's video is coded as a title's, and its later plays start on the picture at its loop point.
//! M6.815: the videos in it move as a title does, and each button plays its own.

use disccraft_dvd::{MotionMenu, build_video_ts, encode_hd_motion_menu, encode_motion_menu};
use disccraft_mpeg2venc::Frame420;
use disccraft_project::{
    Link, MenuBackground, MenuId, MenuLoops, Project, Rect, ThumbnailArea, Tick, VideoStandard,
};
use disccraft_psmux::es::{PictureType, VideoStream, parse_video};
use disccraft_test_support::TempDir;
use disccraft_transcode::hd::{H264Frames, HdCodec, HdOptions};
use disccraft_transcode::{Rendering, Standard, TranscodeOptions, encode_frames};
use std::path::Path;

const TICKS_PER_SECOND: i64 = 254_016_000_000;
/// The background before the loop point, and from it on.
const LEVELS: [u8; 2] = [60, 180];

/// A menu of `seconds` over a video whose picture changes on the frame `loops`, the menu's loop point.
fn project(
    dir: &Path,
    standard: VideoStandard,
    seconds: u32,
    loops: u64,
) -> (Project, MenuId, u64) {
    let (video_standard, height, rate) = match standard {
        VideoStandard::Ntsc => (Standard::Ntsc, 480_u16, (30_000_u64, 1001_u64)),
        VideoStandard::Pal => (Standard::Pal, 576, (25, 1)),
    };
    let frames = (f64::from(seconds) * rate.0 as f64 / rate.1 as f64).round() as u64;
    let options = TranscodeOptions {
        standard: video_standard,
        gop_starts: vec![loops],
        ..TranscodeOptions::default()
    };
    let video = encode_frames(
        frames,
        &mut |take| {
            (0..frames).try_for_each(|index| {
                let level = LEVELS[usize::from(index >= loops)];
                let luma = 720 * usize::from(height);
                take(
                    index,
                    &Frame420 {
                        width: 720,
                        height,
                        y: vec![level; luma],
                        cb: vec![128; luma / 4],
                        cr: vec![128; luma / 4],
                    },
                )
            })
        },
        None,
        &options,
    )
    .unwrap();
    let path = dir.join("background.m2v");
    std::fs::write(&path, video).unwrap();

    let mut project = Project::default();
    project.settings.standard = standard;
    let asset = project.add_asset(&path).unwrap();
    let title = project
        .add_timeline(asset, Some("Main".to_string()))
        .unwrap();
    let menu = project.add_menu(Some("Moving".to_string())).unwrap();
    let play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    project
        .add_button(menu, "Play".to_string(), None, play)
        .unwrap();
    let found = project.menu_mut(menu).unwrap();
    found.background = MenuBackground::Video {
        asset,
        seconds,
        layers: None,
    };
    let ticks = loops as i128 * i128::from(TICKS_PER_SECOND) * rate.1 as i128 / rate.0 as i128;
    found.loop_point = Some(Tick(ticks as i64));
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    (project, menu, frames)
}

fn encoded(project: &Project, menu: MenuId, dir: &Path) -> (MotionMenu, VideoStream) {
    let menu = project.menu(menu).unwrap();
    let play = encode_motion_menu(project, menu, &dir.join("cache")).unwrap();
    let video = parse_video(&all_of(&play.video), 0).unwrap();
    (play, video)
}

/// The bytes of a menu's video.
pub(crate) fn all_of(video: &disccraft_dvd::MenuBytes) -> Vec<u8> {
    video.bytes(0..video.len()).unwrap()
}

/// The corner luma sample of each picture (the buttons are elsewhere), in display order.
fn lumas(video: &[u8]) -> Vec<u8> {
    lumas_at(video, 0)
}

/// The luma sample `at` of each picture, in display order.
fn lumas_at(video: &[u8], at: usize) -> Vec<u8> {
    let mut decoder = craft_video::mpeg2::Decoder::new();
    let mut frames = Vec::new();
    for (at, range) in craft_video::mpeg2::access_units(video)
        .into_iter()
        .enumerate()
    {
        frames.extend(decoder.decode(&video[range], at as i64).unwrap());
    }
    frames.extend(decoder.flush());
    assert_eq!(decoder.errors(), 0, "{:?}", decoder.last_error());
    frames.iter().map(|frame| frame.y[at]).collect()
}

/// A loop point that is no multiple of a GOP: the later plays had started at the nearest one, up to seven pictures
/// away.
#[test]
fn later_plays_start_on_the_loop_points_picture() {
    for (standard, loops, frame) in [
        (VideoStandard::Ntsc, 38, 900_900),
        (VideoStandard::Ntsc, 4, 900_900),
        (VideoStandard::Pal, 31, 1_080_000),
    ] {
        let dir = TempDir::new("moving-menus-loop").unwrap();
        let (project, menu, frames) = project(&dir, standard, 3, loops);
        let (play, video) = encoded(&project, menu, &dir);
        assert_eq!(video.pictures.len() as u64, frames);
        // Coded as a title: with B pictures.
        let b = |picture: &&disccraft_psmux::es::Picture| matches!(picture.kind, PictureType::B);
        assert!(video.pictures.iter().filter(b).count() as u64 > frames / 2);

        let first = video.pictures.iter().map(|picture| picture.pts).min();
        let start = play.loop_start.unwrap();
        assert_eq!(start, loops as i64 * frame);
        let gop = video
            .pictures
            .iter()
            .find(|picture| picture.pts == first.unwrap() + start)
            .unwrap();
        assert!(gop.gop_start && gop.closed_gop, "{standard:?}: {gop:?}");
        for (index, luma) in lumas(&all_of(&play.video)).into_iter().enumerate() {
            let level = LEVELS[usize::from(index as u64 >= loops)];
            assert!(
                luma.abs_diff(level) <= 3,
                "{standard:?} at {index}: {luma}, not {level}"
            );
        }
        // A disc is made of it: a loop point in the first quarter of a second had stopped the build.
        build_video_ts(&project, &dir.join("disc")).unwrap();
    }
}

/// M6.890: the buttons' highlight is a subpicture, and a player has none after a jump until it reads one: the cell the
/// later plays start in has its own, for the wide and the letterboxed picture, at the loop point's picture. (VLC showed
/// no selected button from the loop point on.)
#[test]
fn the_highlight_is_read_again_at_the_loop_point() {
    for (wide, streams) in [(false, vec![0x20_u8]), (true, vec![0x20, 0x21])] {
        let dir = TempDir::new("moving-menus-highlight").unwrap();
        let (mut project, menu, _) = project(&dir, VideoStandard::Ntsc, 3, 38);
        project.menu_mut(menu).unwrap().widescreen = wide;
        build_video_ts(&project, &dir.join("disc")).unwrap();
        let video_ts = dir.join("disc").join("VIDEO_TS");
        let ifo = std::fs::read(video_ts.join("VIDEO_TS.IFO")).unwrap();
        let vob = std::fs::read(video_ts.join("VIDEO_TS.VOB")).unwrap();
        let menus = disccraft_ifo::read_vmgi(&ifo).unwrap().menus.unwrap();
        let cells = &menus.pgcs[0].pgc.cells;
        assert_eq!(cells.len(), 2);
        let mut starts = Vec::new();
        for cell in cells {
            let sectors = cell.first_sector as usize..=cell.last_sector as usize;
            let mut found: Vec<(u8, u64)> = sectors
                .filter_map(|sector| subpicture_start(&vob[sector * 2048..][..2048]))
                .collect();
            found.sort_unstable();
            let subs: Vec<u8> = found.iter().map(|(sub, _)| *sub).collect();
            assert_eq!(subs, streams, "wide {wide}, cell {}", cell.cell_id);
            assert!(found.iter().all(|(_, pts)| *pts == found[0].1));
            starts.push(found[0].1);
        }
        assert_eq!(starts[1] - starts[0], 38 * 3003);
    }
}

/// The sub stream and the time stamp (90 kHz) of the subpicture that starts in a VOB sector.
fn subpicture_start(sector: &[u8]) -> Option<(u8, u64)> {
    // A pack of one private stream 1 packet whose header has a time stamp.
    if sector[14..18] != [0, 0, 1, 0xBD] || sector[21] & 0x80 == 0 {
        return None;
    }
    let sub = sector[23 + usize::from(sector[22])];
    let [a, b, c, d, e] = sector[23..28] else {
        return None;
    };
    let pts = (u64::from(a >> 1) & 7) << 30
        | u64::from(b) << 22
        | u64::from(c >> 1) << 15
        | u64::from(d) << 7
        | u64::from(e >> 1);
    (0x20..0x40).contains(&sub).then_some((sub, pts))
}

/// The one menu of a built disc: each picture's corner luma, its 16-bit sound, its cells (the first picture, and the one
/// after the last) and what its player does.
struct MenuVob {
    lumas: Vec<u8>,
    sound: Vec<u16>,
    cells: Vec<(u64, u64)>,
    disc: disccraft_vm::DiscModel,
}

fn menu_vob(project: &Project, dir: &Path) -> MenuVob {
    build_video_ts(project, dir).unwrap();
    let video_ts = dir.join("VIDEO_TS");
    let vob = std::fs::read(video_ts.join("VIDEO_TS.VOB")).unwrap();
    let mut video = Vec::new();
    disccraft_psmux::demux::demux(&mut vob.as_slice(), Some(&mut video), None, None).unwrap();
    let (mut sound, mut times) = (Vec::new(), Vec::new());
    for (number, sector) in vob.as_chunks::<2048>().0.iter().enumerate() {
        match sector[14..18] {
            // A navigation pack: its VOBU's first and last moment.
            [0, 0, 1, 0xBB] => {
                let at = |from: usize| {
                    let bytes: [u8; 4] = sector[from..from + 4].try_into().unwrap();
                    u64::from(u32::from_be_bytes(bytes))
                };
                times.push((number, at(57), at(61)));
            }
            // Private stream 1 with LPCM: 7 bytes of its own header, the last packet's padding after the samples.
            [0, 0, 1, 0xBD] => {
                let data = 23 + usize::from(sector[22]);
                let end = 20 + usize::from(u16::from_be_bytes([sector[18], sector[19]]));
                if sector[data] == 0xA0 {
                    let (samples, _) = sector[data + 7..end].as_chunks::<2>();
                    sound.extend(samples.iter().map(|two| u16::from_be_bytes(*two)));
                }
            }
            _ => {}
        }
    }
    // The clock runs on over all of it.
    assert!(times.windows(2).all(|two| two[0].2 == two[1].1));
    let ifo = std::fs::read(video_ts.join("VIDEO_TS.IFO")).unwrap();
    let menus = disccraft_ifo::read_vmgi(&ifo).unwrap().menus.unwrap();
    let frame = match project.settings.standard {
        VideoStandard::Ntsc => 3003,
        VideoStandard::Pal => 3600,
    };
    let picture = |time: u64| (time - times[0].1) / frame;
    let cells = menus.pgcs[0].pgc.cells.iter().map(|cell| {
        let sectors = cell.first_sector as usize..=cell.last_sector as usize;
        let mut inside = times.iter().filter(|time| sectors.contains(&time.0));
        let first = inside.next().unwrap();
        (
            picture(first.1),
            picture(inside.next_back().unwrap_or(first).2),
        )
    });
    MenuVob {
        lumas: lumas(&video),
        sound,
        cells: cells.collect(),
        disc: disccraft_vm::load_video_ts(&video_ts).unwrap(),
    }
}

/// M6.1179: a loop of less than ten seconds is on the disc several times in a row, with its sound, so that a player jumps
/// back less often (VLC left out the pictures of every second play of eight seconds). A menu that plays a number of times
/// shows that many, and then goes on.
#[test]
fn a_short_loop_is_on_the_disc_several_times() {
    const STANDARD: VideoStandard = VideoStandard::Pal;
    // A play of three seconds: 75 pictures, the first 31 dark. With a loop point there, the later plays are the 44 bright.
    for (loop_point, loops, cells, runs) in [
        (false, MenuLoops::Forever, vec![(0, 300)], None),
        // (M6.1668: a count is the plays after the first.)
        (false, MenuLoops::Once, vec![(0, 75)], Some(1)),
        (false, MenuLoops::Times(2), vec![(0, 225)], Some(1)),
        (false, MenuLoops::Times(6), vec![(0, 525)], Some(1)),
        (
            false,
            MenuLoops::Times(9),
            vec![(0, 150), (150, 450)],
            Some(2),
        ),
        (
            true,
            MenuLoops::Forever,
            vec![(0, 31), (31, 31 + 6 * 44)],
            None,
        ),
    ] {
        let dir = TempDir::new("moving-menus-short").unwrap();
        let (mut project, menu, frames) = project(&dir, STANDARD, 3, 31);
        assert_eq!(frames, 75);
        // Three seconds of sound: each sample says where in the play it is.
        let place = |at: usize| (at / 4) as u16 + 1;
        let wav = dir.join("sound.wav");
        let samples: Vec<[i16; 2]> = (0..3 * 48_000).map(|at| [place(at) as i16; 2]).collect();
        std::fs::write(&wav, stereo_wav(&samples)).unwrap();
        let asset = project.add_asset(&wav).unwrap();
        let title = *project.timelines.keys().next().unwrap();
        let found = project.menu_mut(menu).unwrap();
        found.audio = Some(asset);
        found.loops = Some(loops);
        if !loop_point {
            found.loop_point = None;
        }
        if runs.is_some() {
            found.end_action = Link::Timeline {
                id: title,
                chapter: 0,
            };
        }
        let seen = pictures_in_the_preview(&project, menu);
        let menu = menu_vob(&project, &dir.join("disc"));
        assert_eq!(menu.cells, cells, "{loops:?}");
        let (first, last) = (menu.cells[0], menu.cells.last().unwrap());
        let on_disc = runs.map(|runs| last.1 - first.0 + (runs as u64 - 1) * (last.1 - last.0));
        assert_eq!(seen, on_disc, "{loops:?}");
        let last = cells.last().unwrap().1 as usize;
        assert_eq!(menu.lumas.len(), last);
        let from = if loop_point { 31 } else { 0 };
        // The frame of the play that is on the screen.
        let shown = |at: usize| {
            if at < 75 {
                at
            } else {
                from + (at - 75) % (75 - from)
            }
        };
        for (at, luma) in menu.lumas.iter().enumerate() {
            let level = LEVELS[usize::from(shown(at) >= 31)];
            assert!(luma.abs_diff(level) <= 3, "{loops:?} at {at}: {luma}");
        }
        // Both channels, with each picture its own sound (1920 samples).
        assert!(menu.sound.len() >= last * 1920 * 2, "{loops:?}");
        for at in 0..last * 1920 {
            let heard = place(shown(at / 1920) * 1920 + at % 1920);
            assert_eq!(menu.sound[at * 2..][..2], [heard; 2], "{loops:?} at {at}");
        }
        // The player sees the menu again `runs` times less one, and goes on.
        let mut vm = disccraft_vm::Vm::start(&menu.disc).unwrap();
        for run in 1..=runs.unwrap_or(4) {
            assert!(
                matches!(vm.location(), disccraft_vm::Location::Menu { .. }),
                "{loops:?}, run {run}"
            );
            vm.time_out_menu().unwrap();
        }
        let on = matches!(vm.location(), disccraft_vm::Location::Title { .. });
        assert_eq!(on, runs.is_some(), "{loops:?}");
    }
}

/// M6.1547: a menu that plays again and again keeps the button the viewer is on (its later plays do not run the commands that
/// choose one, M6.156), with a loop point and without.
#[test]
fn a_menu_that_plays_again_keeps_the_viewers_button() {
    let dir = TempDir::new("moving-menus-button").unwrap();
    let (mut project, menu, _) = project(&dir, VideoStandard::Ntsc, 3, 30);
    let play = project.menu(menu).unwrap().buttons[0].link.clone();
    for name in ["Two", "Three"] {
        let _ = project.add_button(menu, name.to_string(), None, play.clone());
    }
    project.menu_mut(menu).unwrap().default_button = 1;
    let loop_point = project.menu(menu).unwrap().loop_point;
    for (point, loops) in [
        (loop_point, MenuLoops::Forever),
        (None, MenuLoops::Forever),
        (loop_point, MenuLoops::Times(60)),
    ] {
        let found = project.menu_mut(menu).unwrap();
        (found.loop_point, found.loops) = (point, Some(loops));
        found.end_action = match loops {
            MenuLoops::Forever => Link::NotSet,
            _ => play.clone(),
        };
        let model = disccraft_dvd::preview_model(&project).unwrap();
        let mut vm = disccraft_vm::Vm::start(&model).unwrap();
        let shown = |vm: &disccraft_vm::Vm<'_>| match vm.location() {
            disccraft_vm::Location::Menu { button, .. } => Some(*button),
            _ => None,
        };
        assert_eq!(shown(&vm), Some(2), "{loops:?}");
        for wanted in [3, 1] {
            while shown(&vm) != Some(wanted) {
                let _ = vm.press(disccraft_vm::Key::Down).unwrap();
            }
            for _ in 0..3 {
                let _ = vm.time_out_menu().unwrap();
                assert_eq!(shown(&vm), Some(wanted), "{point:?} {loops:?}");
            }
        }
    }
}

/// M6.1538: the pictures (25 a second) of the plays of `menu` that the preview of `project` counts one by one before its end
/// action. `None`: it goes on for ever.
fn pictures_in_the_preview(project: &Project, menu: MenuId) -> Option<u64> {
    let model = disccraft_dvd::preview_model(project).unwrap();
    let times = disccraft_dvd::menu_times(project, menu);
    let mut vm = disccraft_vm::Vm::start(&model).unwrap();
    let mut all = 0.0;
    for _ in 0..100 {
        let from = match (vm.location(), vm.menu_start()) {
            (disccraft_vm::Location::Menu { .. }, Some(disccraft_vm::MenuStart::Program(2))) => {
                times.loop_from
            }
            (disccraft_vm::Location::Menu { .. }, _) => 0.0,
            _ => return Some((all * 25.0_f64).round() as u64),
        };
        all += times.seconds.unwrap() - from;
        vm.time_out_menu().unwrap();
    }
    None
}

/// A loop that ends in pictures full of detail can leave a player's buffer too empty for its own first ones: the plays in
/// a row are then coded as one. (One after the other, the build ended with a mux error.)
#[test]
fn a_short_loop_of_much_detail_is_coded_with_all_its_plays() {
    let dir = TempDir::new("moving-menus-detail").unwrap();
    let (mut project, menu, frames) = project(&dir, VideoStandard::Ntsc, 3, 38);
    let mut dots = 1_u32;
    let mut noise = |count: usize| -> Vec<u8> {
        let next = || {
            dots ^= dots << 13;
            dots ^= dots >> 17;
            dots ^= dots << 5;
            (dots >> 24) as u8
        };
        std::iter::repeat_with(next).take(count).collect()
    };
    let pictures: Vec<Frame420> = (0..frames)
        .map(|at| Frame420 {
            width: 720,
            height: 480,
            y: if (12..frames - 6).contains(&at) {
                vec![60; 720 * 480]
            } else {
                noise(720 * 480)
            },
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        })
        .collect();
    let video = encode_frames(
        frames,
        &mut |take| {
            (0..)
                .zip(&pictures)
                .try_for_each(|(at, picture)| take(at, picture))
        },
        None,
        &TranscodeOptions::default(),
    )
    .unwrap();
    let path = dir.join("noise.m2v");
    std::fs::write(&path, video).unwrap();
    let asset = project.add_asset(&path).unwrap();
    let found = project.menu_mut(menu).unwrap();
    found.loop_point = None;
    found.background = MenuBackground::Video {
        asset,
        seconds: 3,
        layers: None,
    };
    let built = menu_vob(&project, &dir.join("disc"));
    assert_eq!(built.cells, [(0, 360)]);
    assert_eq!(built.lumas.len(), 360);
}

/// M6.1401: a menu plays all of the sound it has, and all of the video behind it: the sound ended after two minutes, and a
/// loop was 30 seconds at most.
#[test]
fn a_menu_is_as_long_as_its_sound_or_its_video() {
    let dir = TempDir::new("moving-menus-whole").unwrap();
    // 35 seconds, bright from the 800th picture on.
    let (mut project, menu, frames) = project(&dir, VideoStandard::Pal, 35, 800);
    assert_eq!(frames, 875);
    let place = |at: usize| (at / 4) as u16;
    let wav = dir.join("sound.wav");
    let samples: Vec<[i16; 2]> = (0..125 * 48_000).map(|at| [place(at) as i16; 2]).collect();
    std::fs::write(&wav, stereo_wav(&samples)).unwrap();
    let sound = project.add_asset(&wav).unwrap();
    let video = project.menu(menu).unwrap().background.clone();
    let MenuBackground::Video { asset, .. } = video else {
        panic!("{video:?}");
    };
    let whole = disccraft_dvd::loop_seconds(&project, asset).unwrap();
    assert_eq!(whole, 35);

    let found = project.menu_mut(menu).unwrap();
    found.loop_point = None;
    found.audio = Some(sound);
    // (The sound under a video ends with it.)
    for (background, pictures) in [
        (
            MenuBackground::Video {
                asset,
                seconds: whole,
                layers: None,
            },
            875,
        ),
        (
            MenuBackground::Color {
                color: [40, 40, 40],
            },
            125 * 25,
        ),
    ] {
        let moves = matches!(background, MenuBackground::Video { .. });
        project.menu_mut(menu).unwrap().background = background;
        let seconds = disccraft_dvd::menu_play_seconds(&project, menu).unwrap();
        assert!((seconds - pictures as f64 / 25.0).abs() < 0.01, "{seconds}");
        let built = menu_vob(&project, &dir.join(format!("disc-{pictures}")));
        assert_eq!(built.cells, [(0, pictures)]);
        assert_eq!(built.lumas.len() as u64, pictures);
        if moves {
            assert!(built.lumas[790].abs_diff(LEVELS[0]) <= 3);
            assert!(built.lumas[874].abs_diff(LEVELS[1]) <= 3);
        }
        let heard = pictures as usize * 1920;
        assert!(built.sound.len() >= heard * 2, "{}", built.sound.len());
        for at in 0..heard {
            assert_eq!(built.sound[at * 2..][..2], [place(at); 2], "at {at}");
        }
    }
}

/// 16-bit stereo at 48 kHz.
fn stereo_wav(samples: &[[i16; 2]]) -> Vec<u8> {
    let size = samples.len() as u32 * 4;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&48_000_u32.to_le_bytes());
    wav.extend_from_slice(&192_000_u32.to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for sample in samples.iter().flatten() {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

/// The same menu drawn again gives the same bytes, however its pictures are shared out over the threads.
#[test]
fn a_play_is_the_same_every_time() {
    let dir = TempDir::new("moving-menus-same").unwrap();
    let (project, menu, _) = project(&dir, VideoStandard::Ntsc, 2, 22);
    let (one, _) = encoded(&project, menu, &dir.join("one"));
    let (two, _) = encoded(&project, menu, &dir.join("two"));
    assert!(all_of(&one.video) == all_of(&two.video));
    // Taken from the cache the third time.
    let (three, _) = encoded(&project, menu, &dir.join("one"));
    assert!(all_of(&one.video) == all_of(&three.video) && three.loop_start == one.loop_start);
}

/// An HD Blu-ray's: MPEG-2 starts a GOP on the loop point's picture, H.264 has an interval that comes to it.
#[test]
fn an_hd_menu_can_be_entered_at_its_loop_point() {
    for codec in [HdCodec::Mpeg2, HdCodec::H264] {
        let dir = TempDir::new("moving-menus-hd").unwrap();
        let (mut project, menu, _) = project(&dir, VideoStandard::Ntsc, 3, 40);
        project.settings.kind = disccraft_project::DiscKind::BluRay;
        project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let options = HdOptions {
            width: 1920,
            height: 1080,
            fps_num: 24_000,
            fps_den: 1001,
            target_kbps: 12_000,
            max_kbps: 20_000,
            codec,
            quality: 3,
            rendering: Rendering::default(),
            mode: disccraft_transcode::RateMode::Vbr,
            interlaced: false,
            wide: true,
            preset: Default::default(),
        };
        let found = project.menu(menu).unwrap();
        let play = encode_hd_motion_menu(&project, found, &dir.join("cache"), &options).unwrap();
        // 40 / 29.97 s is the frame 32 of 23.976 a second.
        let start = play.loop_start.unwrap();
        assert_eq!(start, 32 * 90_000 * 1001 / 24_000);
        assert!(
            play.units
                .iter()
                .any(|unit| unit.keyframe && unit.pts == start),
            "{codec:?}"
        );
    }
}

/// An HD MPEG-2 video with a white bar going right, one field or (`fields` false) one frame at a time.
fn moving_bar(path: &Path, (width, height): (u32, u32), rate: (u32, u32), fields: bool) {
    const STEP: usize = 24;
    let options = HdOptions {
        width,
        height,
        fps_num: rate.0,
        fps_den: rate.1,
        target_kbps: 20_000,
        max_kbps: 30_000,
        codec: HdCodec::Mpeg2,
        quality: 1,
        rendering: Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        interlaced: fields,
        wide: true,
        preset: Default::default(),
    };
    let mut encoder = H264Frames::of_fields(&options, fields.then_some(true)).unwrap();
    let (width, height) = (width as usize, height as usize);
    for index in 0..32 {
        let mut rgb = vec![16_u8; width * height * 3];
        for (y, row) in rgb.chunks_exact_mut(width * 3).enumerate() {
            // The bottom field is shown half a frame later.
            let moment = if fields { 2 * index + y % 2 } else { index };
            let left = STEP * moment;
            row[left * 3..(left + 320) * 3].fill(235);
        }
        encoder.push_rgb(&rgb).unwrap();
    }
    std::fs::write(path, encoder.finish().unwrap().0).unwrap();
}

/// 1080i and 720p of twice a DVD's frames behind a menu: the two fields of each of the menu's frames are two moments, the
/// bottom one's bar further on than the top one's. They had been mixed, or every second frame left out. M6.955: film's
/// pictures are shown for three fields and two in turn (one in four had been shown for four).
#[test]
fn a_background_moves_as_smoothly_as_its_video() {
    for (size, rate, fields) in [
        ((1920, 1080), (30_000, 1001), true),
        ((1280, 720), (60_000, 1001), false),
        ((1280, 720), (24_000, 1001), false),
    ] {
        let dir = TempDir::new("moving-menus-fields").unwrap();
        let (mut project, menu, _) = project(&dir, VideoStandard::Ntsc, 1, 4);
        let path = dir.join("bar.m2v");
        moving_bar(&path, size, rate, fields);
        let asset = project.add_asset(&path).unwrap();
        let found = project.menu_mut(menu).unwrap();
        found.widescreen = true;
        found.loop_point = None;
        found.background = MenuBackground::Video {
            asset,
            seconds: 1,
            layers: None,
        };
        let (play, _) = encoded(&project, menu, &dir);
        each_field_has_its_moment(&all_of(&play.video), size, rate, fields);
    }
}

/// The two fields of each frame of the NTSC menu `video` show [`moving_bar`]'s bar where it is at their times: over the
/// middle 704 of the frame's 720 pixels (M6.1279: a background's picture lies there, and M6.1282 a button's video on a
/// DVD shows its title's whole frame).
fn each_field_has_its_moment(video: &[u8], size: (u32, u32), rate: (u32, u32), fields: bool) {
    let mut decoder = craft_video::mpeg2::Decoder::new();
    let mut frames = Vec::new();
    for range in craft_video::mpeg2::access_units(video) {
        frames.extend(decoder.decode(&video[range], 0).unwrap());
    }
    assert!(frames.len() > 12);
    // The bar's left edge in two lines at the top, above the buttons, one of each field.
    let (width, side) = (704.0, 8.0);
    let step = 24.0 * width / f64::from(size.0);
    let moments = if fields { 2 * rate.0 } else { rate.0 } as usize;
    for (index, frame) in frames.iter().enumerate().take(12) {
        let left = |row: usize| {
            let line = &frame.y[row * 720..(row + 1) * 720];
            line.iter().position(|luma| *luma > 120).unwrap() as f64
        };
        for (row, moment) in [(20, 2 * index), (21, 2 * index + 1)] {
            let expected = side + step * (moment * moments / 60_000) as f64;
            assert!(
                (left(row) - expected).abs() <= 2.0,
                "{size:?} {index}, line {row}: {} for {expected}",
                left(row)
            );
        }
    }
}

/// M6.958: so does the video of a button that plays in the menu: it had been drawn a whole frame at a time, every second
/// moment of 1080i and 59.94p left out and one picture of film in four shown for four fields. (M6.1282: the button shows
/// the 16:9 title's whole frame, the picture in its middle 704 pixels.)
#[test]
fn a_buttons_video_moves_as_smoothly_as_a_title() {
    for (size, rate, fields) in [
        ((1920, 1080), (30_000, 1001), true),
        ((1280, 720), (60_000, 1001), false),
        ((1280, 720), (24_000, 1001), false),
    ] {
        let dir = TempDir::new("moving-menus-button-fields").unwrap();
        let path = dir.join("bar.m2v");
        moving_bar(&path, size, rate, fields);
        let mut project = Project::default();
        let asset = project.add_asset(&path).unwrap();
        let title = project.add_timeline(asset, None).unwrap();
        project.timeline_mut(title).unwrap().widescreen = Some(true);
        let menu = project.add_menu(None).unwrap();
        let play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        let all = Rect {
            x: 0,
            y: 0,
            w: 720,
            h: 480,
        };
        let button = project
            .add_button(menu, String::new(), Some(all), play)
            .unwrap();
        let found = project.menu_mut(menu).unwrap();
        found.buttons[button].thumbnail = Some(ThumbnailArea {
            x: 0,
            y: 0,
            w: 10_000,
            h: 10_000,
        });
        found.animate_buttons = true;
        found.duration_seconds = Some(1);
        let (play, _) = encoded(&project, menu, &dir);
        each_field_has_its_moment(&all_of(&play.video), size, rate, fields);
    }
}

/// Buttons that play the chapters of one video each show their own part of it.
#[test]
fn each_button_plays_its_own_chapter() {
    let dir = TempDir::new("moving-menus-buttons").unwrap();
    let (mut project, menu, _) = project(&dir, VideoStandard::Ntsc, 4, 60);
    let title = *project.timelines.keys().next().unwrap();
    project
        .add_chapter(title, Tick(5 * TICKS_PER_SECOND / 2), None)
        .unwrap();
    let chapter = Link::Timeline {
        id: title,
        chapter: 1,
    };
    project
        .add_button(menu, String::new(), None, chapter)
        .unwrap();
    let found = project.menu_mut(menu).unwrap();
    found.background = MenuBackground::default();
    found.loop_point = None;
    found.animate_buttons = true;
    found.duration_seconds = Some(1);
    for (index, button) in found.buttons.iter_mut().enumerate() {
        button.label = String::new();
        button.rect = Rect {
            x: 60 + 320 * index as u16,
            y: 100,
            w: 240,
            h: 160,
        };
        button.thumbnail = ThumbnailArea::within(button.rect, button.rect);
        assert!(button.thumbnail.is_some());
    }
    let (play, _) = encoded(&project, menu, &dir);
    let mut decoder = craft_video::mpeg2::Decoder::new();
    let mut frames = Vec::new();
    let video = all_of(&play.video);
    for range in craft_video::mpeg2::access_units(&video) {
        frames.extend(decoder.decode(&video[range], 0).unwrap());
    }
    assert!(frames.len() > 20);
    for (index, frame) in frames.iter().enumerate() {
        for (x, level) in [(180, LEVELS[0]), (500, LEVELS[1])] {
            let luma = frame.y[180 * 720 + x];
            assert!(luma.abs_diff(level) <= 4, "{index} at {x}: {luma}");
        }
    }
}

/// M6.1656: a menu longer than its video (Encore CS6's, once its video is replaced by a shorter one) is black after the
/// video's end, behind its buttons, as Encore CS6's DVD and Blu-ray are (docs/encore-behavior.md 9.151). It went on
/// with the video's last picture. On a DVD, and in an HD Blu-ray's MPEG-2 at 720p.
#[test]
fn a_menu_longer_than_its_video_is_black_after_it() {
    let dir = TempDir::new("moving-menus-black").unwrap();
    // One second, bright from the 15th picture on, in a menu of 3 seconds.
    let (mut project, menu, frames) = project(&dir, VideoStandard::Ntsc, 1, 15);
    assert_eq!(frames, 30);
    let found = project.menu_mut(menu).unwrap();
    found.loop_point = None;
    let MenuBackground::Video { seconds, .. } = &mut found.background else {
        panic!("{:?}", found.background)
    };
    *seconds = 3;
    let wanted = |index: usize, per_picture: usize| match index / per_picture {
        0..15 => LEVELS[0],
        15..30 => LEVELS[1],
        _ => 16,
    };
    let (play, video) = encoded(&project, menu, &dir);
    assert_eq!(video.pictures.len(), 90);
    for (index, luma) in lumas(&all_of(&play.video)).into_iter().enumerate() {
        let level = wanted(index, 1);
        assert!(
            luma.abs_diff(level) <= 3,
            "DVD at {index}: {luma}, not {level}"
        );
    }
    project.settings.kind = disccraft_project::DiscKind::BluRay;
    project.settings.bd_video = disccraft_project::BdVideo::Hd720p59;
    let options = HdOptions {
        width: 1280,
        height: 720,
        fps_num: 60_000,
        fps_den: 1001,
        target_kbps: 12_000,
        max_kbps: 20_000,
        codec: HdCodec::Mpeg2,
        quality: 3,
        rendering: Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        interlaced: false,
        wide: true,
        preset: Default::default(),
    };
    let found = project.menu(menu).unwrap();
    let play = encode_hd_motion_menu(&project, found, &dir.join("hd-cache"), &options).unwrap();
    // (Its 180 pictures again and again: a short play is in its clip several times over, M6.1180.)
    // (Above the middle of the 4:3 picture between the bars.)
    let pictures = lumas_at(&all_of(&play.data), 640 + 20 * 1280);
    assert_eq!(pictures.len() % 180, 0);
    for (index, luma) in pictures.into_iter().enumerate() {
        let level = wanted(index % 180, 2);
        assert!(
            luma.abs_diff(level) <= 3,
            "HD at {index}: {luma}, not {level}"
        );
    }
}

/// M6.1794: the same menu over an MKV and an MP4 whose pictures start 5 ms after their sound (M6.1789: each is shown on the
/// disc's picture nearest to it): its last picture was shown twice before the black, the file's end coming that much later.
#[test]
fn a_menu_over_a_video_late_in_its_file_is_black_right_after_it() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        disccraft_test_support::skipped("a menu over an MKV and an MP4");
        return;
    };
    let mut wrong = Vec::new();
    for (standard, second) in [(VideoStandard::Ntsc, 30), (VideoStandard::Pal, 25)] {
        let dir = TempDir::new("moving-menus-late").unwrap();
        let (mut project, menu, frames) = project(&dir, standard, 1, 15);
        assert_eq!(frames, second as u64);
        let run = |line: &str| {
            let done = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-nostdin", "-y"])
                .args(line.split(' '))
                .current_dir(dir.path())
                .status();
            assert!(done.unwrap().success(), "{line}");
        };
        run("-i background.m2v -c:v libx264 -crf 10 -bf 2 pictures.mkv");
        run("-f lavfi -i sine=duration=1 -c:a ac3 sound.ac3");
        for name in ["late.mkv", "late.mp4"] {
            run(&format!(
                "-itsoffset 0.005 -i pictures.mkv -i sound.ac3 -map 0:v -map 1:a -c copy {name}"
            ));
            let asset = project.add_asset(&dir.join(name)).unwrap();
            let found = project.menu_mut(menu).unwrap();
            found.loop_point = None;
            found.background = MenuBackground::Video {
                asset,
                seconds: 3,
                layers: None,
            };
            let (play, _) = encoded(&project, menu, &dir);
            let levels: Vec<u8> = lumas(&all_of(&play.video))
                .into_iter()
                .map(|luma| {
                    *[16, LEVELS[0], LEVELS[1]]
                        .iter()
                        .min_by_key(|level| luma.abs_diff(**level))
                        .unwrap()
                })
                .collect();
            let wanted: Vec<u8> = (0..3 * second)
                .map(|index| match index {
                    0..15 => LEVELS[0],
                    _ if index < second => LEVELS[1],
                    _ => 16,
                })
                .collect();
            if levels != wanted {
                let shown = [LEVELS[0], LEVELS[1], 16]
                    .map(|level| levels.iter().filter(|shown| **shown == level).count());
                wrong.push(format!("{standard:?} {name}: {shown:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
