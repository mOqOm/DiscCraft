//! Menu VOB and VMGM menu table construction.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

use disccraft_ifo::{
    AudioAttr, AudioCoding, BcdTime, Cell, CellAddress, MenuAttributes, MenuPgc, Pgc, ROOT_MENU,
    Resolution, Standard, VideoAttr, VmCommand, VmgMenus, VtsMenuPgc, VtsMenus,
};
use disccraft_menu::{ButtonGeometry, MenuPictures, RenderedMenu, render_disc_menu};
use disccraft_mpeg2venc::{Standard as StillStandard, StillOptions, encode_still, rgb_to_frame420};
use disccraft_nav::{DiscMenus, HiddenKind, MenuNav, TitleSetMenus, VmgmMenu};
use disccraft_project::{
    DiscKind, LETTERBOX_MOST_BUTTONS, MAX_BUTTONS, MAX_MENU_SECONDS, MAX_MOVING_MENU_SECONDS, Menu,
    MenuBackground, MenuId, Project,
};
use disccraft_psmux::es::{VideoStream, parse_video, parse_video_reader};
use disccraft_psmux::mux::hli::{Hli, HliButton};
use disccraft_psmux::mux::menu::{MenuVobInput, mux_menu_vob};
use disccraft_psmux::mux::{
    AudioSource, MuxExtra, MuxInput, SubpictureUnit, VobsLayout, mux_vobs_with,
};
use disccraft_psmux::sink::{SECTOR, SectorSink as _, SeekSink, VOB_FILE_MAX_SECTORS};
use disccraft_spu::{Bitmap, SpuParams, encode_spu};
use disccraft_transcode::{Standard as TranscodeStandard, TranscodeError};

use crate::thumbnails::{pictures, still_thumbnails};
use crate::{DvdError, vm_commands};

mod hd_cache;
mod made;
#[cfg(test)]
mod pinned;
mod play;
mod room;
mod run;
mod shown;
mod sources;
mod still_size;
pub(crate) use play::DVD_BITRATE;
use play::{Play, PlayFormat};
pub(crate) use room::PlayOnDisc;
pub use room::{menu_play_seconds, menus_cut};
pub(crate) use room::{plays, sound_seconds, vob_bits};
use run::Run;
pub use shown::{MenuTimes, menu_plays_again, menu_times};
pub use sources::{MenuBytes, MenuSound};
pub(crate) use still_size::{StillVideo, still_videos};
pub(crate) use still_size::{
    still_worked_out as still_menus_worked_out, working_out as still_menus_working_out,
    working_out_for as still_menu_working_out_for,
};

const START_DTS: i64 = 8_100_000;
const MAX_STILL_BYTES: usize = 224 * 1024;
/// The longest still time of a cell, in seconds, and the one that holds it for good.
const LONGEST_STILL: u32 = 254;
const HELD: u8 = 0xFF;
const NTSC_FPS_NUM: f64 = 30000.0;
const NTSC_FPS_DEN: f64 = 1001.0;
const PAL_FPS: f64 = 25.0;
/// The most frames a play has: those of [`MAX_MOVING_MENU_SECONDS`] at 59.94 a second.
const MOST_FRAMES: usize = 1_400_000;
/// The code an MPEG-2 stream ends with.
const SEQUENCE_END: [u8; 4] = [0, 0, 1, 0xB7];

/// Built menu PGC, cell address, and VOBU starts.
type MenuBuild = (MenuPgc, Vec<CellAddress>, Vec<u32>);
/// The VOB file of a domain's menus, which is written as they are made (M6.1401: it was in memory whole).
type MenuSink<'a> = SeekSink<'a, File>;

/// Build VMGM menu tables and the optional `VIDEO_TS.VOB`: the menus in the VMGM, the PGCs without cells that go to
/// those in a title set's menus (M6.1301), and the hidden PGCs.
pub(crate) fn build_menus(
    project: &Project,
    menus: &DiscMenus,
    video_ts: &Path,
    standard: Standard,
    cache_dir: &Path,
) -> Result<(VmgMenus, u64), DvdError> {
    if project.menus.len() != menus.vmgm.len() {
        return Err(invalid("menu count mismatch"));
    }

    let mut pgcs = Vec::new();
    let mut cells = Vec::new();
    let mut vobu_starts = Vec::new();
    let context = MenuContext::of(project, standard, cache_dir);
    let mut built = 0usize;
    let mut sound = false;

    let vobs_sectors = write_menu_vob(&video_ts.join("VIDEO_TS.VOB"), &mut |sink| {
        for (menu, placed) in project.menus.values().zip(&menus.vmgm) {
            let nav_menu = match placed {
                VmgmMenu::Own(nav_menu) => nav_menu,
                VmgmMenu::Door {
                    pre, title_menu, ..
                } => {
                    pgcs.push(MenuPgc {
                        title_menu: *title_menu,
                        pgc: command_pgc(pre),
                    });
                    continue;
                }
            };
            let vob_id = menu_vob_id(built)?;
            built = built.saturating_add(1);
            sound |= menu.audio.is_some();
            let (pgc, addresses, starts) = build_menu_vob(&context, menu, nav_menu, vob_id, sink)?;

            pgcs.push(pgc);
            cells.extend(addresses);
            vobu_starts.extend(starts);
        }
        Ok(())
    })?;

    for hidden in &menus.hidden {
        pgcs.push(MenuPgc {
            title_menu: hidden.kind == HiddenKind::TitleButton,
            pgc: command_pgc(&hidden.pre),
        });
    }

    // Menus with sound share the one VMGM audio stream: 48 kHz 16-bit stereo LPCM.
    let menus = VmgMenus {
        language: *b"en",
        pgcs,
        cells,
        vobu_starts,
        vobs_sectors,
        audio: sound.then_some(MENU_AUDIO),
    };

    Ok((menus, sector_bytes(vobs_sectors)))
}

/// M6.1301: the menus of title set `set.vts` (its VTSM) with their `VTS_xx_0.VOB`: its root menu's entry PGC (to the
/// menu a VMGM PGC asks for, or the MENU key during its titles), then the menus of the other aspect ratio than the first
/// menu's, at theirs. Their sound is one LPCM stream, as the VMGM's.
pub(crate) fn build_title_set_menus(
    project: &Project,
    set: &TitleSetMenus,
    video_ts: &Path,
    standard: Standard,
    cache_dir: &Path,
) -> Result<(VtsMenus, u64), DvdError> {
    let context = MenuContext::of(project, standard, cache_dir);
    let mut pgcs = vec![VtsMenuPgc {
        entry: Some(ROOT_MENU),
        pgc: command_pgc(&set.root),
    }];
    let mut cells = Vec::new();
    let mut vobu_starts = Vec::new();
    let mut wide = None;
    let mut sound = false;
    let name = format!("VTS_{:02}_0.VOB", set.vts);
    let vobs_sectors = write_menu_vob(&video_ts.join(name), &mut |sink| {
        for (index, nav_menu) in set.menus.iter().enumerate() {
            let menu = project
                .menus
                .get(&nav_menu.menu)
                .ok_or_else(|| invalid("menu does not exist"))?;
            wide = Some(project.menu_wide_on_disc(menu));
            sound |= menu.audio.is_some();
            let vob_id = menu_vob_id(index)?;
            let (pgc, addresses, starts) = build_menu_vob(&context, menu, nav_menu, vob_id, sink)?;
            pgcs.push(VtsMenuPgc {
                entry: None,
                pgc: pgc.pgc,
            });
            cells.extend(addresses);
            vobu_starts.extend(starts);
        }
        Ok(())
    })?;
    let wide = wide.ok_or_else(|| invalid("a title set's menus without a menu"))?;
    let menus = VtsMenus {
        language: *b"en",
        pgcs,
        cells,
        vobu_starts,
        vobs_sectors,
        attributes: Some(MenuAttributes {
            video: VideoAttr {
                standard,
                wide,
                resolution: Resolution::Full,
                mpeg1: false,
            },
            audio: sound.then_some(MENU_AUDIO),
            subpicture: true,
        }),
    };
    Ok((menus, sector_bytes(vobs_sectors)))
}

/// The sound of menus: 48 kHz 16-bit stereo LPCM.
const MENU_AUDIO: AudioAttr = AudioAttr {
    coding: AudioCoding::Lpcm,
    channels: 2,
    language: None,
    bits: 16,
    sample_rate: 48_000,
};

/// A menu domain's PGC without cells that runs `pre` (a hidden PGC, a door to a title set's menus, a title set's root
/// menu).
fn command_pgc(pre: &[disccraft_nav::Cmd]) -> Pgc {
    Pgc {
        prohibited_ops: crate::UOP_TIME_PLAY,
        pre: vm_commands(pre),
        ..Pgc::default()
    }
}

/// What every menu of a build shares.
struct MenuContext<'a> {
    project: &'a Project,
    standard: Standard,
    /// Where menu audio is converted to WAV.
    cache_dir: &'a Path,
    /// How long the moving menus of a DVD play there, and at what rate, as they share their files' room ([`room`]).
    plays: BTreeMap<MenuId, PlayOnDisc>,
}

impl<'a> MenuContext<'a> {
    fn of(project: &'a Project, standard: Standard, cache_dir: &'a Path) -> Self {
        let plays = match project.settings.kind {
            DiscKind::Dvd => plays(project, &room::sound_seconds),
            DiscKind::BluRay => BTreeMap::new(),
        };
        Self {
            project,
            standard,
            cache_dir,
            plays,
        }
    }

    /// [`MenuContext::of`] with the standard of the project's disc.
    fn new(project: &'a Project, cache_dir: &'a Path) -> Self {
        let standard = crate::ifo_standard(project.settings.standard);
        Self::of(project, standard, cache_dir)
    }

    /// How the moving menu `menu` plays on the disc.
    fn play(&self, menu: &Menu) -> Result<PlayOnDisc, DvdError> {
        match self.plays.get(&menu.id) {
            Some(play) => Ok(*play),
            None => play_by_itself(self.project, menu),
        }
    }
}

/// How the moving menu `menu` plays on a disc that has room for it.
fn play_by_itself(project: &Project, menu: &Menu) -> Result<PlayOnDisc, DvdError> {
    if let Some(play) = room::by_itself(project, menu, &room::sound_seconds) {
        return Ok(play);
    }
    // Its sound, which it is as long as, cannot be read.
    let sound = menu_audio_path(project, menu)?;
    Err(match disccraft_transcode::probe_audio_seconds(sound) {
        Err(err) => unsupported_menu(menu, err),
        Ok(_) => unsupported_menu(menu, "the length of its sound cannot be told"),
    })
}

/// Build one menu PGC, cell address, and VOBU starts. A video background, menu audio or motion buttons make a
/// moving menu (a still picture with audio loops like a motion menu).
fn build_menu_vob(
    context: &MenuContext<'_>,
    menu: &Menu,
    nav_menu: &MenuNav,
    vob_id: u16,
    sink: &mut MenuSink<'_>,
) -> Result<MenuBuild, DvdError> {
    if menu.is_motion() {
        return build_motion_menu_vob(context, menu, nav_menu, vob_id, sink);
    }

    build_still_menu_vob(
        context.project,
        menu,
        nav_menu,
        vob_id,
        context.standard,
        sink,
    )
}

/// Build one still menu PGC, cell address, and VOBU start.
fn build_still_menu_vob(
    project: &Project,
    menu: &Menu,
    nav_menu: &MenuNav,
    vob_id: u16,
    standard: Standard,
    sink: &mut MenuSink<'_>,
) -> Result<MenuBuild, DvdError> {
    let frames = still_thumbnails(project, menu);
    let thumbnails = pictures(&frames);
    let rendered = render_disc_menu(
        project,
        menu,
        MenuPictures {
            background: None,
            thumbnails: &thumbnails,
        },
    )
    .map_err(|err| invalid(&err.to_string()))?;
    let frame = rgb_to_frame420(rendered.width, rendered.height, &rendered.rgb)
        .map_err(|err| invalid(&err.to_string()))?;

    let options = StillOptions {
        standard: still_standard(standard),
        max_bytes: MAX_STILL_BYTES,
        wide: project.menu_wide_on_disc(menu),
    };

    let mut still = encode_still(&frame, &options).map_err(|err| invalid(&err.to_string()))?;
    ensure_sequence_end(&mut still);

    let video = parse_video(&still, START_DTS).map_err(|err| invalid(&err.to_string()))?;
    let letterbox = has_letterbox(project, menu, &rendered);
    let spu = encode_menu_spu(&rendered)?;
    let letterbox_spu = letterbox
        .then(|| encode_letterbox_spu(&rendered))
        .transpose()?;
    let hli = build_hli(project, menu, nav_menu, &rendered, letterbox)?;

    let first_sector = sink.sectors();

    let input = MenuVobInput {
        video: &video,
        video_data: &still,
        spu: &spu,
        letterbox_spu: letterbox_spu.as_deref(),
        hli: hli.as_ref(),
        vob_id,
        ntsc: standard == Standard::Ntsc,
        first_sector,
    };

    let layout = mux_menu_vob(&input, sink).map_err(|err| DvdError::Mux(err.to_string()))?;
    let duration = layout
        .e_ptm
        .checked_sub(layout.s_ptm)
        .ok_or_else(|| invalid("menu duration underflow"))?;

    let playback_time = |times: usize| {
        let times = u64::try_from(times).unwrap_or(u64::MAX);
        BcdTime::from_90k(u64::from(duration).saturating_mul(times), standard)
    };
    let cell = |still_time: u8| Cell {
        vob_id,
        cell_id: 1,
        stc_discontinuity: true,
        seamless: false,
        still_time,
        playback_time: playback_time(1),
        first_sector: layout.first_sector,
        last_vobu_start: layout.first_sector,
        last_sector: layout.last_sector,
        command: 0,
    };
    let stills = still_times(menu, nav_menu);

    let pgc = Pgc {
        prohibited_ops: nav_menu.prohibited_ops | crate::UOP_TIME_PLAY,
        playback_time: playback_time(stills.len()),
        audio_streams: 0,
        subpicture_streams: 1,
        letterbox_subpictures: letterbox,
        program_entry_cells: vec![1],
        cells: stills.into_iter().map(cell).collect(),
        pre: vm_commands(&nav_menu.pre),
        // After the still time the player runs the post commands: the end action.
        post: vm_commands(&nav_menu.post),
        cell_commands: Vec::new(),
        palette: rendered.palette,
        ..Pgc::default()
    };

    let address = CellAddress {
        vob_id,
        cell_id: 1,
        first_sector: layout.first_sector,
        last_sector: layout.last_sector,
    };

    Ok((
        MenuPgc {
            title_menu: nav_menu.title_menu,
            pgc,
        },
        vec![address],
        vec![layout.first_sector],
    ))
}

/// The still times of a still menu's cells: its duration when it has an end action to go to, otherwise held until a button
/// is pressed.
///
/// M6.1390: a menu that stays longer than a still time says is the same cell several times in a row, each with its own. (Encore
/// CS6 writes every menu with a duration as one cell of that length, whose VOBUs after the picture's are a NAV pack alone.
/// VLC takes a cell so small for its time for a still one and holds it once more for as long, for good from 255 seconds
/// on: such a menu never comes to its end action there.)
fn still_times(menu: &Menu, nav_menu: &MenuNav) -> Vec<u8> {
    let Some(seconds) = menu.duration_seconds.filter(|_| !nav_menu.post.is_empty()) else {
        return vec![HELD];
    };
    still_cells(seconds)
}

/// The still times of the cells of a menu shown for `seconds`.
fn still_cells(seconds: u32) -> Vec<u8> {
    // In tenths of a second: the picture itself is shown for 0.4 s before each still time.
    let cell = |still: u32| 10 * still + 4;
    let mut left = cell(seconds.clamp(1, MAX_MENU_SECONDS));
    let mut stills = Vec::new();
    // Up to half a second is left of the rounding of the last.
    while left > 5 {
        let still = (left.saturating_sub(4) + 5) / 10;
        let still = still.clamp(1, LONGEST_STILL);
        left = left.saturating_sub(cell(still));
        stills.push(u8::try_from(still).unwrap_or(HELD));
    }
    stills
}

/// Build one motion menu PGC, cell address, and VOBU starts: the video background (or the still picture, for a
/// still menu with audio) for the loop's length, and the menu audio cut or padded to it. M6.1179: a short loop is there
/// several times in a row ([`Run`]).
fn build_motion_menu_vob(
    context: &MenuContext<'_>,
    menu: &Menu,
    nav_menu: &MenuNav,
    vob_id: u16,
    sink: &mut MenuSink<'_>,
) -> Result<MenuBuild, DvdError> {
    let play = motion_parts(context, menu)?;
    let video = parsed(&play.video).map_err(|err| mux_menu_error(menu, err))?;
    let rate = PlayFormat::Dvd(transcode_standard(context.standard)).rate();
    let frames = u64::try_from(video.pictures.len()).unwrap_or(u64::MAX);
    let ends = !nav_menu.post.is_empty();
    let run = run_of(DiscKind::Dvd, (menu, ends), frames, rate);
    let input = MotionVob {
        nav_menu,
        vob_id,
        first: &play.first,
        loops: run.loops,
    };
    if !run.repeats() {
        let audio = play.audio.as_ref();
        return input.build(context, menu, (&play.video, audio), play.loop_start, sink);
    }
    let audio = run_sound(context, menu, run, rate)?;
    let back_to = run
        .back_to()
        .and_then(|frame| play::frame_time(frame, rate, 27_000_000));
    let sectors = sink.sectors();
    if let Some(data) = run.video(&play.video, &video) {
        match input.build(context, menu, (&data, audio.as_ref()), back_to, sink) {
            // The play's end leaves the decoder's buffer too empty for its start.
            Err(DvdError::Mux(_)) => sink
                .take_back(sink.sectors().saturating_sub(sectors))
                .map_err(|err| invalid_menu(menu, err))?,
            built => return built,
        }
    }
    let data = encode_run(context, menu, run, &play.first)?;
    input.build(context, menu, (&data, audio.as_ref()), back_to, sink)
}

/// How often the plays of `menu` are on a disc of `kind`, whose one play has `frames` at `rate`; `ends`: whether it goes on
/// to something after the last of them.
fn run_of(kind: DiscKind, (menu, ends): (&Menu, bool), frames: u64, rate: (u32, u32)) -> Run {
    let loops = match menu.effective_plays() {
        disccraft_project::MenuLoops::Times(_) if !ends => disccraft_project::MenuLoops::Forever,
        loops => loops,
    };
    let loop_frame = play::loop_frame(menu, rate, frames);
    Run::of(kind, loops, frames, loop_frame, rate)
}

/// The run of `menu` on the project's disc, one play of which takes `seconds`, and the frames a second there.
fn run_on_disc(project: &Project, menu: &Menu, seconds: f64) -> (Run, (u32, u32)) {
    let settings = &project.settings;
    let hd = (settings.kind == DiscKind::BluRay)
        .then(|| settings.bd_video.hd())
        .flatten();
    let rate = hd.map_or_else(
        || crate::prepare::disc_rate(settings.standard),
        |(_, _, num, den)| (num, den),
    );
    // As `frame_count` and `hd_frame_count`. `as` saturates, and a menu is minutes at most.
    let frames = (seconds * f64::from(rate.0) / f64::from(rate.1.max(1))).round() as u64;
    let ends = menu.end_action != disccraft_project::Link::NotSet;
    (
        run_of(settings.kind, (menu, ends), frames.max(1), rate),
        rate,
    )
}

/// How long `menu`, whose one play takes `seconds`, is on the project's disc.
pub(crate) fn seconds_on_disc(project: &Project, menu: &Menu, seconds: f64) -> f64 {
    let (run, _) = run_on_disc(project, menu, seconds);
    seconds * run.frames() as f64 / run.one_play().max(1) as f64
}

/// M6.1180: how a moving menu of a Blu-ray plays: its clip has several plays in a row when it is a short loop
/// ([`encode_motion_menu`], [`encode_hd_motion_menu`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipPlays {
    /// How often the clip plays: [`disccraft_project::MenuLoops::Times`] in all (the first play too) before the menu's
    /// end action.
    pub loops: disccraft_project::MenuLoops,
    /// Whether it plays from a mark within it after the first time: its `loop_start`.
    pub from_mark: bool,
}

/// How the clip of the moving menu `menu` of a Blu-ray plays.
///
/// # Errors
///
/// When the menu's sound, which is as long as the menu, cannot be read.
pub fn clip_plays(project: &Project, menu: &Menu) -> Result<ClipPlays, DvdError> {
    let (run, _) = run_on_disc(project, menu, play_by_itself(project, menu)?.seconds);
    Ok(ClipPlays {
        loops: run.loops,
        from_mark: run.back_to().is_some() && run.loops != disccraft_project::MenuLoops::Once,
    })
}

/// The sound of all the plays of `menu` in `run` at `rate`.
fn run_sound(
    context: &MenuContext<'_>,
    menu: &Menu,
    run: Run,
    rate: (u32, u32),
) -> Result<Option<MenuSound>, DvdError> {
    let seconds = context.play(menu)?.seconds;
    // Of the whole of its pictures: the sound of a longer one goes on to their end.
    let whole = run.one_play() as f64 * f64::from(rate.1) / f64::from(rate.0.max(1));
    menu_audio(context, menu, whole)?
        .map(|sound| run.sound(&sound, rate, seconds))
        .transpose()
        .map_err(|err| mux_menu_error(menu, err))
}

/// The video of all the plays of `menu` in `run`, coded as one and kept in the cache beside the one play; `first`: the
/// play's first picture drawn.
fn encode_run(
    context: &MenuContext<'_>,
    menu: &Menu,
    run: Run,
    first: &RenderedMenu,
) -> Result<MenuBytes, DvdError> {
    let source = motion_source(context.project, menu)?;
    let format = PlayFormat::Dvd(transcode_standard(context.standard));
    let play = Play::open(context.project, menu, source, format);
    let pieces: Vec<_> = run.pieces().collect();
    coded_video(
        context,
        (menu, Some(run)),
        (&play, first),
        &pieces,
        run.gop_starts(),
    )
}

/// The MPEG-2 video of the `pieces` of `play`, one play of `menu` or all those of a run, with a GOP starting on the frames
/// `gop_starts` of it: from the cache, or made and kept there. `first`: the play's first picture drawn. M6.1672: kept by
/// what it is made of ([`made`]), which the name of the project's menu points to.
fn coded_video(
    context: &MenuContext<'_>,
    (menu, run): (&Menu, Option<Run>),
    (play, first): (&Play<'_>, &RenderedMenu),
    pieces: &[Range<u64>],
    gop_starts: Vec<u64>,
) -> Result<MenuBytes, DvdError> {
    let cache_dir = context.cache_dir;
    let pointer = motion_pointer(context, menu, None, run);
    let pointed = pointer.as_deref().and_then(made::pointed_to);
    let for_preview =
        |made| point_for_preview(context, (menu, None, run), pointer.as_deref(), made);
    if let Some((made, kept)) =
        pointed.and_then(|made| Some((made, kept_video(&made_paths(cache_dir, made))?)))
    {
        for_preview(made);
        return Ok(kept);
    }
    // One kept by an earlier version under the name of the project's menu.
    let earlier = motion_cache_path(context, menu, run);
    if let Some((earlier, kept)) = earlier
        .as_ref()
        .and_then(|earlier| Some((earlier, kept_video(earlier)?)))
    {
        // M6.1691: named by what it is made of too, as the build now names what it makes, so that the name of the
        // project's menu and the preview's point to it.
        let made = context.play(menu).ok().and_then(|found| {
            let standard = transcode_standard(context.standard);
            let coding = play
                .dvd_coding((standard, found.rates), &gop_starts, MOTION_CACHE_VERSION)
                .ok()?;
            let frames: u64 = pieces.iter().map(|piece| piece.end - piece.start).sum();
            let made = made::Made {
                probe: made::probe(&coding, frames, &first.rgb),
                whole: play.made_of(&coding, pieces, false).ok()?.whole(),
            };
            let (video, marker) = made_paths(cache_dir, made);
            if !(video.is_file() && marker.is_file()) {
                link_or_copy(&earlier.0, &video).ok()?;
                std::fs::write(&marker, b"ok").ok()?;
            }
            Some(made)
        });
        if let Some(made) = made {
            if let Some(pointer) = &pointer {
                made::point(pointer, made);
            }
            for_preview(made);
        }
        return Ok(kept);
    }
    let rates = context.play(menu)?.rates;
    let standard = transcode_standard(context.standard);
    let coding = play
        .dvd_coding((standard, rates), &gop_starts, MOTION_CACHE_VERSION)
        .map_err(|err| unsupported_menu(menu, err))?;
    let frames: u64 = pieces.iter().map(|piece| piece.end - piece.start).sum();
    let probe = made::probe(&coding, frames, &first.rgb);
    let kept = made::kept_of(cache_dir, "motion-", probe);
    if !kept.is_empty() {
        let found = play
            .made_of(&coding, pieces, false)
            .map_err(|err| unsupported_menu(menu, err))?;
        let made = made::Made {
            probe,
            whole: found.whole(),
        };
        if kept.contains(&made.whole)
            && let Some(video) = kept_video(&made_paths(cache_dir, made))
        {
            if let Some(pointer) = &pointer {
                made::point(pointer, made);
            }
            for_preview(made);
            return Ok(video);
        }
    }
    let part = part_file(context, menu)?;
    let mut made_of = made::MadeOf::new(&coding);
    let written = write_video(&part, &mut |write| {
        play.dvd_video((standard, rates), pieces, &gop_starts, &mut made_of, write)
    });
    if let Err(err) = written {
        let _ = std::fs::remove_file(&part);
        return Err(unsupported_menu(menu, err));
    }
    // (A cache that cannot be written only means the next build encodes it again.)
    let made = (made_of.pictures() == frames).then(|| made::Made {
        probe,
        whole: made_of.whole(),
    });
    match made.map(|made| (made, made_paths(cache_dir, made))) {
        Some((made, (video, marker))) if disccraft_project::finish_file(&part, &video).is_ok() => {
            if std::fs::write(&marker, b"ok").is_ok() {
                if let Some(pointer) = &pointer {
                    made::point(pointer, made);
                }
                for_preview(made);
            }
            sources::in_file(&video)
        }
        _ => sources::in_passing_file(part),
    }
}

/// M6.1672: the video of a DVD's play `made` of what it is made of in `cache_dir`, and its marker.
fn made_paths(cache_dir: &Path, made: made::Made) -> (PathBuf, PathBuf) {
    let name = made.name("motion-");
    (
        crate::cache::file(cache_dir, &format!("{name}.m2v")),
        crate::cache::file(cache_dir, &format!("{name}.ok")),
    )
}

/// M6.1691: puts the file `from` also at `to`: a hard link, else a copy written whole under another name first.
fn link_or_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    let part = disccraft_project::part_of(to);
    let copied = std::fs::copy(from, &part).and_then(|_| disccraft_project::finish_file(&part, to));
    if copied.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    copied.map(|_| ())
}

/// M6.1672: the file that points from the name of one play of `menu` of the whole project ([`motion_cache_key`]; of a
/// disc with HD menus encoded with `hd`), or of all the plays of `run`, to the play it is made of.
fn motion_pointer(
    context: &MenuContext<'_>,
    menu: &Menu,
    hd: Option<&disccraft_transcode::hd::HdOptions>,
    run: Option<Run>,
) -> Option<PathBuf> {
    let key = motion_cache_key(context, menu, hd)?;
    let prefix = if hd.is_some() {
        "motion-hd-"
    } else {
        "motion-"
    };
    Some(crate::cache::file(
        context.cache_dir,
        &format!("{prefix}{key:016x}{}.made", run_name(run)),
    ))
}

/// M6.1676: the projects the project preview names the motion menus by, each with the cache folder of the job that
/// gave it, while it runs ([`PreviewNames`]).
static PREVIEW_NAMES: std::sync::Mutex<Vec<(u64, PathBuf, std::sync::Arc<Project>)>> =
    std::sync::Mutex::new(Vec::new());
static NEXT_PREVIEW_NAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn preview_names() -> std::sync::MutexGuard<'static, Vec<(u64, PathBuf, std::sync::Arc<Project>)>> {
    PREVIEW_NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// M6.1676: while it lives, each motion menu (and each menu whose still picture plays under a sound) that a build or
/// render with the cache `cache_dir` makes or takes from it is named in it by `project` too: the project as the
/// project preview looks for it ([`rendered_motion_menu`], [`rendered_hd_motion_menu`]). The build makes the menus of
/// the project as it builds it, with a black video for each timeline of sound alone (made in the cache), the language
/// the window gives the audio and a Blu-ray's parental versions of its titles, which the preview cannot work out without
/// making that black: it did not find them, said that the menu was not rendered and showed it standing still (since the
/// language was given, M13.8, and the black, M6.1335). (Kept for the cache folder, not the thread: a Blu-ray's menus are
/// made side by side. While jobs with other projects use the same cache, none is named.)
#[must_use]
pub struct PreviewNames(u64);

impl PreviewNames {
    /// The menus made in `cache_dir` are named by `project` too, until this goes.
    pub fn of(project: Project, cache_dir: &Path) -> Self {
        let id = NEXT_PREVIEW_NAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = crate::cache::comparable(cache_dir);
        preview_names().push((id, dir, std::sync::Arc::new(project)));
        Self(id)
    }
}

impl Drop for PreviewNames {
    fn drop(&mut self) {
        let mut names = preview_names();
        if let Some(at) = names.iter().position(|(id, ..)| *id == self.0) {
            let _ = names.swap_remove(at);
        }
    }
}

/// M6.1676: points the name the project preview gives `menu` ([`PreviewNames`]; of a disc with HD menus encoded with
/// `hd`) to the play `made`, when it is another than `pointer`, the menu's name in the project it is made of. (The
/// preview plays one play: not the plays a run makes together.)
fn point_for_preview(
    context: &MenuContext<'_>,
    (menu, hd, run): (
        &Menu,
        Option<&disccraft_transcode::hd::HdOptions>,
        Option<Run>,
    ),
    pointer: Option<&Path>,
    made: made::Made,
) {
    if run.is_some() {
        return;
    }
    let project = {
        let names = preview_names();
        if names.is_empty() {
            return;
        }
        let dir = crate::cache::comparable(context.cache_dir);
        let mut named = names
            .iter()
            .filter(|(_, at, _)| *at == dir)
            .map(|(.., project)| project);
        let Some(project) = named.next() else {
            return;
        };
        if named.any(|other| other != project) {
            return;
        }
        std::sync::Arc::clone(project)
    };
    let Some(found) = project.menu(menu.id) else {
        return;
    };
    let other = MenuContext::new(&project, context.cache_dir);
    if let Some(path) =
        motion_pointer(&other, found, hd, None).filter(|path| Some(path.as_path()) != pointer)
    {
        made::point(&path, made);
    }
}

/// The file in the cache a play of `menu` is written to, before it is what it is.
fn part_file(context: &MenuContext<'_>, menu: &Menu) -> Result<PathBuf, DvdError> {
    let dir = context.cache_dir;
    std::fs::create_dir_all(dir).map_err(|err| crate::io_error(dir, err))?;
    let tag = crate::prepare::part_tag();
    Ok(dir.join(format!("menu-{}-video.{tag}.part", menu.id.0)))
}

/// What makes a video, giving it a piece at a time to what it is called with.
type MakeVideo<'a> = dyn FnMut(&mut dyn FnMut(&[u8]) -> Result<(), TranscodeError>) -> Result<(), TranscodeError>
    + 'a;

/// Writes the MPEG-2 video that `make` makes to the file `path`, its sequence end at its end.
fn write_video(path: &Path, make: &mut MakeVideo<'_>) -> Result<(), TranscodeError> {
    let wrong = |error: std::io::Error| TranscodeError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    let mut file = BufWriter::with_capacity(1 << 20, File::create(path).map_err(wrong)?);
    let mut last = [0_u8; 4];
    make(&mut |piece| {
        for byte in piece.iter().skip(piece.len().saturating_sub(last.len())) {
            let [_, second, third, fourth] = last;
            last = [second, third, fourth, *byte];
        }
        file.write_all(piece).map_err(wrong)
    })?;
    if last != SEQUENCE_END {
        file.write_all(&SEQUENCE_END).map_err(wrong)?;
    }
    file.flush().map_err(wrong)
}

/// The pictures of the MPEG-2 video `video`.
fn parsed(video: &MenuBytes) -> Result<VideoStream, disccraft_psmux::es::EsError> {
    parse_video_reader(sources::Through::new(video.as_ref()), START_DTS)
}

/// What a moving menu's VOB has besides its pictures and sound.
struct MotionVob<'a> {
    nav_menu: &'a MenuNav,
    vob_id: u16,
    /// The first picture: the buttons' geometry and highlight for the whole menu.
    first: &'a RenderedMenu,
    /// How many times it plays.
    loops: disccraft_project::MenuLoops,
}

impl MotionVob<'_> {
    /// Multiplexes `video_data` and `audio` as the menu's VOB, whose later plays start `loop_start` (27 MHz) after the
    /// first picture, and makes its PGC.
    fn build(
        &self,
        context: &MenuContext<'_>,
        menu: &Menu,
        (video_data, audio): (&MenuBytes, Option<&MenuSound>),
        loop_start: Option<i64>,
        sink: &mut MenuSink<'_>,
    ) -> Result<MenuBuild, DvdError> {
        let Self {
            nav_menu,
            vob_id,
            first,
            loops,
        } = *self;
        let standard = context.standard;
        let video = parsed(video_data).map_err(|err| mux_menu_error(menu, err))?;
        let first_pts = video
            .pictures
            .iter()
            .map(|p| p.pts)
            .min()
            .ok_or_else(|| invalid_menu(menu, "motion menu has no pictures"))?;
        let letterbox = has_letterbox(context.project, menu, first);
        // M6.890: the highlight's subpicture at the menu's first picture, and again at the loop point: the later plays jump
        // there, and a player shows no subpicture it has not read since the jump (the selected button lost its highlight).
        let shown_from: Vec<i64> = std::iter::once(first_pts)
            .chain(loop_start.and_then(|start| first_pts.checked_add(start)))
            .collect();
        let units = |data: Vec<u8>| -> Vec<SubpictureUnit> {
            shown_from
                .iter()
                .map(|&pts| SubpictureUnit {
                    pts,
                    data: data.clone(),
                })
                .collect()
        };
        let spu = encode_menu_spu(first).map_err(|err| invalid_menu(menu, err))?;
        let mut subpictures = vec![units(spu)];
        if letterbox {
            let data = encode_letterbox_spu(first).map_err(|err| invalid_menu(menu, err))?;
            subpictures.push(units(data));
        }
        let hli = build_hli(context.project, menu, nav_menu, first, letterbox)
            .map_err(|err| invalid_menu(menu, err))?;

        let base_sector = sink.sectors();

        let input = MuxInput {
            video: &video,
            video_data: video_data.as_ref(),
            audio: audio
                .into_iter()
                .map(|sound| AudioSource::Lpcm(&sound.stream, sound.samples.as_ref()))
                .collect(),
            audio_start_pts: first_pts,
            // One cell, or two split at the loop point, where a GOP starts.
            cell_starts: std::iter::once(0).chain(loop_start).collect(),
            vob_id,
            ntsc: standard == Standard::Ntsc,
            subpictures,
        };

        let extra = MuxExtra {
            highlight: hli.as_ref(),
            base_sector,
            ..MuxExtra::default()
        };

        let layout =
            mux_vobs_with(&input, &extra, sink).map_err(|err| mux_menu_error(menu, err))?;
        let pgc = MotionPgc {
            vob_id,
            standard,
            palette: first.palette,
            audio: audio.is_some(),
            letterbox,
        };
        build_motion_pgc(menu, (nav_menu, loops), &pgc, &layout)
    }
}

/// A motion menu's pictures and sound, encoded (DVD and Blu-ray menus share them).
pub struct MotionMenu {
    /// The first picture: the buttons' geometry and highlight for the whole menu.
    pub first: RenderedMenu,
    /// The MPEG-2 video elementary stream, ending with a sequence end code: of one play, or of a Blu-ray's short loop of
    /// those that are there in a row ([`clip_plays`]).
    pub video: MenuBytes,
    /// The menu audio as 48 kHz 16-bit stereo LPCM, cut or padded to the length of the video.
    pub audio: Option<MenuSound>,
    /// Where the later plays start (27 MHz from the first picture): the picture at the menu's loop point, where a GOP
    /// starts (M6.804). `None`: from the first picture.
    pub loop_start: Option<i64>,
}

impl MotionMenu {
    /// The video from its start on, for what reads it through.
    #[must_use]
    pub fn read_video(&self) -> impl std::io::Read + '_ {
        sources::Through::new(self.video.as_ref())
    }
}

/// Encodes one play of a motion menu (see [`Menu::is_motion`]): its video background, or its still picture with
/// the motion buttons playing, and its audio (converted to WAV in `cache_dir`). M6.1180: of a short loop on a Blu-ray, as
/// many as there are in a row: a DVD's are put together by its build, which knows how fast a player gets them.
///
/// # Errors
///
/// Returns [`DvdError`] when a source cannot be read or the pictures cannot be encoded.
pub fn encode_motion_menu(
    project: &Project,
    menu: &Menu,
    cache_dir: &Path,
) -> Result<MotionMenu, DvdError> {
    let context = MenuContext::new(project, cache_dir);
    let play = motion_parts(&context, menu)?;
    if project.settings.kind != DiscKind::BluRay {
        return Ok(play);
    }
    let (run, rate) = run_on_disc(project, menu, context.play(menu)?.seconds);
    if !run.repeats() {
        return Ok(play);
    }
    let parsed = |video: &MenuBytes| parsed(video).map_err(|err| mux_menu_error(menu, err));
    // One play again and again, unless its end leaves a player's buffer too empty for its start.
    let again = run
        .video(&play.video, &parsed(&play.video)?)
        .map(|video| Ok::<_, DvdError>((run::fits_main_level(&parsed(&video)?), video)))
        .transpose()?;
    let video = match again {
        Some((true, video)) => video,
        _ => encode_run(&context, menu, run, &play.first)?,
    };
    Ok(MotionMenu {
        first: play.first,
        video,
        audio: run_sound(&context, menu, run, rate)?,
        loop_start: run
            .back_to()
            .and_then(|frame| play::frame_time(frame, rate, 27_000_000)),
    })
}

/// The plays of a motion menu's clip for an HD Blu-ray disc ([`clip_plays`]): H.264 or MPEG-2 at the disc's HD size and
/// rate.
pub struct HdMotionMenu {
    /// The first picture: the buttons' geometry and highlight for the whole menu.
    pub first: RenderedMenu,
    /// The elementary stream (H.264: Annex B).
    pub data: MenuBytes,
    /// Its access units, time stamps in 90 kHz from 0. (Between them there may be bytes that are in none.)
    pub units: Vec<disccraft_transcode::hd::AccessUnit>,
    /// The menu audio as 48 kHz 16-bit stereo LPCM, cut or padded to the menu's length.
    pub audio: Option<MenuSound>,
    /// The time of the picture at the menu's loop point, in the access units' time. Later plays start on the last
    /// picture up to it a player can start decoding at. `None`: from the first picture.
    pub loop_start: Option<i64>,
}

/// Encodes one play of a motion menu (see [`Menu::is_motion`]) as H.264 of `options`' size and rate (an HD
/// Blu-ray disc's menus): its video background (each frame read at that size), or its still picture with the motion
/// buttons playing, and its audio. A play made before with the same options (File ▸ Render ▸ Motion Menu, or an
/// earlier build of the same project: M6.387) is taken from `cache_dir`; one encoded here is kept there. M6.1180: of a short
/// loop, as many plays as there are in a row ([`clip_plays`]): the one again and again when a player's buffer allows it, else
/// encoded as one.
///
/// # Errors
///
/// Returns [`DvdError`] when a source cannot be read or the pictures cannot be encoded.
pub fn encode_hd_motion_menu(
    project: &Project,
    menu: &Menu,
    cache_dir: &Path,
    options: &disccraft_transcode::hd::HdOptions,
) -> Result<HdMotionMenu, DvdError> {
    let context = MenuContext::new(project, cache_dir);
    let source = motion_source(project, menu)?;
    let seconds = context.play(menu)?.seconds;
    let rate = (options.fps_num, options.fps_den);
    let frames = hd_frame_count(seconds, rate).map_err(|err| invalid_menu(menu, err))?;
    let play = Play::open(project, menu, source, PlayFormat::Hd(options));
    // Also with a play kept in the cache: the buttons' geometry and highlight.
    let first = play.first().map_err(|err| unsupported_menu(menu, err))?;
    let loop_frame = play::loop_frame(menu, rate, frames);
    let encoded = |pieces: &[std::ops::Range<u64>], start: Option<u64>, run: Option<Run>| {
        // M6.1029: one from before with pictures a Blu-ray player gets late is made again.
        let fits = |kept: &(MenuBytes, Vec<disccraft_transcode::hd::AccessUnit>)| {
            run::fits_the_buffer((&kept.0, &kept.1), options)
        };
        let made_play =
            |made: made::Made| hd_cache::HdMotionCache::new(cache_dir, &made.name("motion-hd-"));
        // M6.1672: kept by what it is made of ([`made`]), which the name of the project's menu points to.
        let pointer = motion_pointer(&context, menu, Some(options), run);
        let pointed = pointer.as_deref().and_then(made::pointed_to);
        let for_preview = |made| {
            point_for_preview(
                &context,
                (menu, Some(options), run),
                pointer.as_deref(),
                made,
            );
        };
        if let Some((made, kept)) =
            pointed.and_then(|made| Some((made, made_play(made).read().filter(fits)?)))
        {
            for_preview(made);
            return Ok::<_, DvdError>(kept);
        }
        // One kept by an earlier version under the name of the project's menu.
        let cache = hd_motion_cache(&context, menu, options, run);
        let kept = cache
            .as_ref()
            .and_then(hd_cache::HdMotionCache::read)
            .filter(fits);
        if let (Some(kept), Some(earlier)) = (kept, cache.as_ref()) {
            // M6.1691: named by what it is made of too, as `coded_video` does with a DVD's.
            let made = play
                .hd_coding(options, start, MOTION_CACHE_VERSION)
                .ok()
                .and_then(|coding| {
                    let frames: u64 = pieces.iter().map(|piece| piece.end - piece.start).sum();
                    let made = made::Made {
                        probe: made::probe(&coding, frames, &first.rgb),
                        whole: play.made_of(&coding, pieces, true).ok()?.whole(),
                    };
                    let named = made_play(made);
                    (named.is_ready() || named.take_from(earlier)).then_some(made)
                });
            if let Some(made) = made {
                if let Some(pointer) = &pointer {
                    made::point(pointer, made);
                }
                for_preview(made);
            }
            return Ok(kept);
        }
        let coding = play
            .hd_coding(options, start, MOTION_CACHE_VERSION)
            .map_err(|err| unsupported_menu(menu, err))?;
        let frames: u64 = pieces.iter().map(|piece| piece.end - piece.start).sum();
        let probe = made::probe(&coding, frames, &first.rgb);
        let kept = made::kept_of(cache_dir, "motion-hd-", probe);
        if !kept.is_empty() {
            let found = play
                .made_of(&coding, pieces, true)
                .map_err(|err| unsupported_menu(menu, err))?;
            let made = made::Made {
                probe,
                whole: found.whole(),
            };
            if kept.contains(&made.whole)
                && let Some(kept) = made_play(made).read().filter(fits)
            {
                if let Some(pointer) = &pointer {
                    made::point(pointer, made);
                }
                for_preview(made);
                return Ok(kept);
            }
        }
        let part = part_file(&context, menu)?;
        let mut made_of = made::MadeOf::new(&coding);
        let written = play.hd_video(options, pieces, start, (&part, &mut made_of));
        let units = written.map_err(|err| {
            let _ = std::fs::remove_file(&part);
            unsupported_menu(menu, err)
        })?;
        let data = sources::in_passing_file(part)?;
        if made_of.pictures() == frames {
            let made = made::Made {
                probe,
                whole: made_of.whole(),
            };
            let kept = made_play(made);
            kept.store(options.codec, data.as_ref(), &units);
            if kept.is_ready() {
                if let Some(pointer) = &pointer {
                    made::point(pointer, made);
                }
                for_preview(made);
            }
        }
        Ok((data, units))
    };
    let (data, units) = encoded(std::slice::from_ref(&(0..frames)), loop_frame, None)?;
    let ends = menu.end_action != disccraft_project::Link::NotSet;
    let run = run_of(DiscKind::BluRay, (menu, ends), frames, rate);
    if !run.repeats() {
        let audio = menu_audio(&context, menu, seconds)?;
        return Ok(HdMotionMenu {
            first,
            data,
            units,
            audio,
            loop_start: loop_frame.and_then(|frame| play::frame_time(frame, rate, 90_000)),
        });
    }
    let (data, units) = match run.units((&data, &units), options) {
        Some(again) => again,
        None => {
            let pieces: Vec<_> = run.pieces().collect();
            encoded(&pieces, run.back_to(), Some(run))?
        }
    };
    Ok(HdMotionMenu {
        first,
        data,
        units,
        audio: run_sound(&context, menu, run, rate)?,
        loop_start: run
            .back_to()
            .and_then(|frame| play::frame_time(frame, rate, 90_000)),
    })
}

/// M6.1420: the encoder's settings of the HD menus of a Blu-ray disc of `settings` (`None` for one with SD menus), as its build
/// codes their moving ones (`disccraft_bd`'s, which a test there keeps the same as these).
#[must_use]
pub fn hd_menu_options(
    settings: &disccraft_project::DiscSettings,
) -> Option<disccraft_transcode::hd::HdOptions> {
    use disccraft_transcode::hd::{HdCodec, HdOptions};
    let video = settings.bd_video;
    let (width, height, fps_num, fps_den) = video.hd()?;
    let mpeg2 = settings.bd_codec.mpeg2(video);
    let (target_kbps, max_kbps) = crate::prepare::hd_menu_kbps(mpeg2);
    let codec = if mpeg2 { HdCodec::Mpeg2 } else { HdCodec::H264 };
    Some(HdOptions {
        width,
        height,
        fps_num,
        fps_den,
        target_kbps,
        max_kbps,
        codec,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering::default(),
        mode: disccraft_transcode::RateMode::Vbr,
        // H.264 of a 1080i format: coded as interlaced frames (M12.28).
        interlaced: codec == HdCodec::H264 && video.interlaced(),
        wide: false,
        preset: Default::default(),
    })
}

/// Where one play of `menu` for an HD Blu-ray disc encoded with `options` is kept in the cache (M6.387), or all the plays
/// of `run` encoded as one: named as [`motion_cache_path`]'s, and after the options too.
fn hd_motion_cache(
    context: &MenuContext<'_>,
    menu: &Menu,
    options: &disccraft_transcode::hd::HdOptions,
    run: Option<Run>,
) -> Option<hd_cache::HdMotionCache> {
    let key = motion_cache_key(context, menu, Some(options))?;
    Some(hd_cache::HdMotionCache::new(
        context.cache_dir,
        &format!("motion-hd-{key:016x}{}", run_name(run)),
    ))
}

/// What is added to the name of a play's files for those of all the plays of `run`. (What follows a `.` is not the cache
/// file's key: the cache keeps them as long as the play's.)
fn run_name(run: Option<Run>) -> String {
    run.map_or_else(String::new, |run| format!(".{}-frames", run.frames()))
}

/// The number of frames of `seconds` at `rate` (numerator, denominator).
fn hd_frame_count(seconds: f64, (num, den): (u32, u32)) -> Result<u64, DvdError> {
    if !seconds.is_finite() || seconds < 0.0 || num == 0 || den == 0 {
        return Err(invalid("motion menu duration invalid"));
    }
    let rounded = (seconds * f64::from(num) / f64::from(den)).round();
    if !(1.0..=MOST_FRAMES as f64).contains(&rounded) {
        return Err(invalid("motion menu frame count out of range"));
    }
    // Inside 1..=`MOST_FRAMES`: exact.
    Ok(rounded as u64)
}

/// The pictures and sound of one play of a motion menu.
fn motion_parts(context: &MenuContext<'_>, menu: &Menu) -> Result<MotionMenu, DvdError> {
    let (project, standard) = (context.project, context.standard);
    let source = motion_source(project, menu)?;
    let seconds = context.play(menu)?.seconds;
    let frames = frame_count(seconds, standard).map_err(|err| invalid_menu(menu, err))?;
    let format = PlayFormat::Dvd(transcode_standard(standard));
    let play = Play::open(project, menu, source, format);
    // Also with a play kept in the cache: the buttons' geometry and highlight.
    let first = play.first().map_err(|err| unsupported_menu(menu, err))?;
    let loop_frame = play::loop_frame(menu, format.rate(), frames);
    // A play encoded before (File ▸ Render ▸ Motion Menu, or an earlier build of the same project) is taken
    // from the cache.
    let video = coded_video(
        context,
        (menu, None),
        (&play, &first),
        std::slice::from_ref(&(0..frames)),
        loop_frame.into_iter().collect(),
    )?;
    let audio = menu_audio(context, menu, seconds)?;
    Ok(MotionMenu {
        first,
        video,
        audio,
        loop_start: loop_frame.and_then(|frame| play::frame_time(frame, format.rate(), 27_000_000)),
    })
}

/// The video kept at the first path, when its marker is at the second one.
fn kept_video((video, marker): &(PathBuf, PathBuf)) -> Option<MenuBytes> {
    (video.is_file() && marker.is_file())
        .then(|| sources::in_file(video).ok())
        .flatten()
        .filter(|video| !video.is_empty())
}

/// Where one play of `menu`'s motion video is kept in the cache, or all the plays of `run` encoded as one, and its
/// marker: named after everything it is made of (the whole project as saved, and the size and time of every file the
/// project uses), so any change makes another; `None` when the project cannot be put in words.
fn motion_cache_path(
    context: &MenuContext<'_>,
    menu: &Menu,
    run: Option<Run>,
) -> Option<(PathBuf, PathBuf)> {
    let key = motion_cache_key(context, menu, None)?;
    let key = format!("motion-{key:016x}{}", run_name(run));
    Some((
        crate::cache::file(context.cache_dir, &format!("{key}.m2v")),
        crate::cache::file(context.cache_dir, &format!("{key}.ok")),
    ))
}

/// Adds to a menu's name that the pictures of its video `file` (the asset `number`) were taken at the wrong times (the keys of
/// the others stay as they were).
fn hash_wrong_times(
    (number, file): (u64, &Path),
    rate: (u32, u32),
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;

    // M6.828: pictures whose times are rounded, and film with 3:2 pulldown, were taken at the wrong times.
    if disccraft_transcode::times_are_rounded(file, rate) {
        (number, "rounded times").hash(hasher);
    }
    // M6.1789: pictures that start just after the menu's were all shown one of its late.
    if disccraft_transcode::starts_just_after_a_disc_picture(file, rate) {
        (number, "nearest pictures").hash(hasher);
    }
    if disccraft_transcode::film_is_pulled_down(file, rate) {
        (number, "pulled down").hash(hasher);
    }
    if disccraft_transcode::film_says_times_too_soon(file) {
        (number, "times too soon").hash(hasher);
    }
    // M6.1195: and so was that of an MP4 whose pictures are timed for two and three fields of 59.94.
    if disccraft_transcode::mp4_film_is_in_fields(file, rate) {
        (number, "film in fields").hash(hasher);
    }
}

/// The name of one play of `menu`: a hash of everything it is made of, and of the HD options it is encoded with.
fn motion_cache_key(
    context: &MenuContext<'_>,
    menu: &Menu,
    hd: Option<&disccraft_transcode::hd::HdOptions>,
) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // M6.827, M6.859, M6.1401: a project saved before is made of the same (its marks are not written when they are not set).
    let as_before = Project {
        counts_last_pictures: false,
        ends_with_pictures: false,
        plays_whole_videos: false,
        ..context.project.clone()
    };
    disccraft_project::to_json(&as_before)
        .ok()?
        .hash(&mut hasher);
    menu.id.0.hash(&mut hasher);
    (context.standard == Standard::Ntsc).hash(&mut hasher);
    if let Some(options) = hd {
        format!("{options:?}").hash(&mut hasher);
    }
    for asset in context.project.assets.values() {
        let file = asset.media_file();
        if let Ok(metadata) = std::fs::metadata(&*file) {
            metadata.len().hash(&mut hasher);
            metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_nanos())
                .hash(&mut hasher);
        }
        // M6.797: a picture whose colours are not sRGB's was drawn in the wrong colours.
        if asset.kind == disccraft_project::AssetKind::Image {
            hash_own_colours(&file, &mut hasher);
        }
        // M6.1049: a PNG stored turned or mirrored was drawn as it is stored.
        if asset.kind == disccraft_project::AssetKind::Image
            && disccraft_transcode::is_turned_png(&file)
        {
            "upright".hash(&mut hasher);
        }
    }
    // M6.899: a still menu with audio was as long as the audio whatever its duration.
    if menu.audio.is_some()
        && menu.duration_seconds.is_some()
        && !matches!(menu.background, MenuBackground::Video { .. })
    {
        "its duration".hash(&mut hasher);
    }
    // M6.804: the later plays started up to half a second away from the loop point.
    if menu.effective_loop_point().is_some() {
        "from its picture".hash(&mut hasher);
    }
    let rate = hd.map_or_else(
        || crate::prepare::disc_rate(context.project.settings.standard),
        |options| (options.fps_num, options.fps_den),
    );
    // M6.815: the two fields of an interlaced video in the menu were mixed.
    for asset in menu_videos(context.project, menu) {
        let scan = disccraft_transcode::field_type(&asset.media_file());
        if scan.is_some_and(|scan| scan != disccraft_transcode::FieldType::Progressive) {
            (asset.id.0, "its fields").hash(&mut hasher);
        }
        hash_wrong_times((asset.id.0, &asset.media_file()), rate, &mut hasher);
        // M6.827: the last pictures of an MP4 that holds them back were left out.
        if disccraft_transcode::seconds_without_the_last_pictures(&asset.media_file()).is_some() {
            (asset.id.0, "last pictures").hash(&mut hasher);
        }
        // M6.959: pictures the file says are shown mirrored were drawn as they are coded.
        if disccraft_transcode::is_mirrored(&asset.media_file()) {
            (asset.id.0, "mirrored").hash(&mut hasher);
        }
        // M6.859: the last picture of an AVI was held for as long as its sound ran on.
        if disccraft_transcode::seconds_with_the_sound_after(&asset.media_file()).is_some() {
            (asset.id.0, "held picture").hash(&mut hasher);
        }
    }
    let interlaced = hd.is_none_or(disccraft_transcode::hd::HdOptions::has_fields);
    hash_button_videos(context.project, menu, (rate, interlaced), &mut hasher);
    if hd.is_none() {
        hash_sd_shape(context, menu, &mut hasher);
    }
    if let MenuBackground::Video { asset, .. } = &menu.background
        && let Some(asset) = context.project.assets.get(asset)
    {
        hash_background_colours(&asset.media_file(), &mut hasher);
    }
    // M6.1500: a background of MPEG-1 had its colours half a pixel to one side.
    if let MenuBackground::Video { asset, .. } = &menu.background
        && let Some(asset) = context.project.assets.get(asset)
        && disccraft_transcode::has_chroma_between(&asset.media_file())
    {
        "chroma between".hash(&mut hasher);
    }
    // M6.838: a background's first picture was the one before its file's cut.
    if let MenuBackground::Video { asset, .. } = &menu.background
        && let Some(asset) = context.project.assets.get(asset)
        && disccraft_transcode::started_before_its_cut(&asset.media_file())
    {
        "cut start".hash(&mut hasher);
    }
    if let MenuBackground::Video { asset, .. } = &menu.background
        && let Some(asset) = context.project.assets.get(asset)
    {
        hash_background_pace(&asset.media_file(), rate, interlaced, &mut hasher);
    }
    // M6.1656: a menu longer than its video went on with its last picture (it is black there).
    if goes_past_its_video(context.project, menu) {
        "black after its video".hash(&mut hasher);
    }
    hash_shorter_play(context.project, menu, &mut hasher);
    hash_place_on_disc(context, menu, &mut hasher);
    MOTION_CACHE_VERSION.hash(&mut hasher);
    Some(hasher.finish())
}

/// What the colours of a menu's background video add to the name of what is made of the menu: nothing for those of an
/// ordinary film (M6.1096: one of HDR or wide colours was drawn as an ordinary film's; M6.1123: the brightest parts of an HDR
/// film of more light than most were white; M6.1513: the fields of an interlaced one had their colours mixed; M9.182: and
/// one whose colours the media readers read otherwise now, [`disccraft_transcode::colours_read_otherwise`]).
fn hash_background_colours(file: &Path, hasher: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    // M9.182: a stream's full range was taken for its box's studio range, and ProRes's own primaries for BT.709's.
    if disccraft_transcode::colours_read_otherwise(file) {
        "colours read otherwise".hash(hasher);
    }
    if !disccraft_transcode::has_wide_colours(file) {
        return;
    }
    "wide colours".hash(hasher);
    if disccraft_transcode::is_bright_film(file) {
        "bright film".hash(hasher);
    }
    if disccraft_transcode::has_wide_fields(file) {
        "wide fields".hash(hasher);
    }
}

/// What a picture's colours add to the name of what is made of a menu: nothing for one in sRGB (M6.797: one whose colours
/// are not sRGB's was drawn in the wrong colours; M6.1513: one of PQ that says it is brighter than 1,000 cd/m² had its
/// highlights white).
fn hash_own_colours(file: &Path, hasher: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    if disccraft_transcode::has_own_colours(file) {
        "in srgb".hash(hasher);
        if disccraft_transcode::is_bright_still(file) {
            "bright".hash(hasher);
        }
    }
}

/// What of an SD menu's shape its motion menu's cache key holds (`hasher`).
fn hash_sd_shape(context: &MenuContext<'_>, menu: &Menu, hasher: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    let wide = context.project.menu_wide_on_disc(menu);
    let video = match &menu.background {
        MenuBackground::Video { asset, .. } => context.project.assets.get(asset),
        _ => None,
    };
    // M6.836: a background between black bars at its left and right (a 4:3 video in a 16:9 menu) was too narrow on an SD
    // disc.
    if let Some(asset) = video
        && disccraft_transcode::was_drawn_narrow(
            &asset.media_file(),
            transcode_standard(context.standard),
            wide,
        )
    {
        "side bars".hash(hasher);
    }
    // M6.1279: a background video lies in the middle 704 of the frame's 720 pixels on an SD disc (702 on PAL, M6.1282).
    if let Some(asset) = video
        && disccraft_transcode::moved_by_the_active_width(
            &asset.media_file(),
            transcode_standard(context.standard),
            wide,
        )
    {
        crate::prepare::active_width_tag(context.project.settings.standard).hash(hasher);
    }
    // M6.1307: its width is to the nearest two pixels (a 4:3 one on PAL 702 from pixel 9, 704 from 8 before).
    if let Some(asset) = video
        && disccraft_transcode::placed_in_twos(
            &asset.media_file(),
            transcode_standard(context.standard),
            wide,
        )
    {
        "width in twos".hash(hasher);
    }
    // M6.1301: a DVD menu of the other aspect ratio than the first menu's was made at the first menu's.
    if wide != context.project.menus_wide() {
        "its own aspect ratio".hash(hasher);
    }
}

/// Adds to a play's name what makes the background from `video` move otherwise than it did before, on a disc of `rate`
/// (numerator, denominator) frames a second, `interlaced` or not.
fn hash_background_pace(
    video: &Path,
    rate: (u32, u32),
    interlaced: bool,
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    let has_fields_rate = matches!(rate, (30_000, 1001) | (25, 1));
    // M6.955: a background of film, or of another rate than the disc's, was drawn a whole frame at a time, one of its
    // pictures in a few shown twice as long as the others.
    if has_fields_rate && disccraft_transcode::is_paced_by_fields(video, rate) {
        "by fields".hash(hasher);
    }
    // M6.1148: film in a background of more pictures was shown with some of its pictures twice and others left out.
    if disccraft_transcode::has_film_in_more_pictures(video, rate, interlaced) {
        "film in more pictures".hash(hasher);
        // M6.1195: and some of its first pictures were the file's at their times.
        if disccraft_transcode::film_is_told_late(video) {
            "film from its start".hash(hasher);
        }
    }
    // M6.956: an interlaced background of another rate than the disc's was drawn one moment a frame.
    if has_fields_rate && disccraft_transcode::has_moments_of_another_rate(video, rate) {
        "moments".hash(hasher);
    }
}

/// Adds to a play's name what makes it end before the menu's seconds do (M6.1145): a background video that ends within the
/// last of them, whose last picture stood still for the rest.
fn hash_shorter_play(
    project: &Project,
    menu: &Menu,
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    if let MenuBackground::Video { asset, seconds, .. } = &menu.background
        && background_seconds(project, menu, *asset, *seconds) < f64::from(*seconds)
    {
        "to its end".hash(hasher);
    }
}

/// Adds to a play's name how long it is and at what rate it is coded when those are not what they were before M6.1401: the
/// sound of a menu ended after two minutes, a play after ten, and every one was coded at the one rate.
fn hash_place_on_disc(
    context: &MenuContext<'_>,
    menu: &Menu,
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    let Ok(play) = context.play(menu) else {
        return;
    };
    let before = match (&menu.background, menu.motion_seconds()) {
        (MenuBackground::Video { .. }, _) => play.whole,
        (_, Some(_)) => play.whole.min(600.0),
        _ => play.whole.min(120.0),
    };
    if play.seconds != before {
        ("as long as", play.seconds.to_bits()).hash(hasher);
    }
    let hd = context.project.settings.kind == DiscKind::BluRay;
    if !hd && play.rates != DVD_BITRATE {
        ("coded at", play.rates).hash(hasher);
    }
}

/// Adds to a play's name what makes the videos in `menu`'s buttons others than they were drawn before, on a disc of `rate`
/// (numerator, denominator) frames a second, `interlaced` or not.
fn hash_button_videos(
    project: &Project,
    menu: &Menu,
    (rate, interlaced): ((u32, u32), bool),
    hasher: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    let seconds = menu.motion_seconds().unwrap_or(u32::MAX);
    for thumbnail in menu_thumbnails(project, menu) {
        // (M6.1324: a picture kept in a converted button's frame does not move.)
        let plays = menu.plays_buttons() && !thumbnail.kept;
        let source = &thumbnail.source;
        // M6.1096: a picture of HDR or wide colours was drawn as an ordinary film's (also one that does not move).
        let wide = |asset: &disccraft_project::Asset| {
            disccraft_transcode::has_wide_colours(&asset.media_file())
        };
        if project.assets.get(&source.asset).is_some_and(wide) {
            (thumbnail.button, "wide colours").hash(hasher);
        }
        let bright = |asset: &disccraft_project::Asset| {
            disccraft_transcode::is_bright_film(&asset.media_file())
        };
        if project.assets.get(&source.asset).is_some_and(bright) {
            (thumbnail.button, "bright film").hash(hasher);
        }
        // M6.1500: one of MPEG-1 had its colours half a pixel to one side.
        let between = |asset: &disccraft_project::Asset| {
            disccraft_transcode::has_chroma_between(&asset.media_file())
        };
        if project.assets.get(&source.asset).is_some_and(between) {
            (thumbnail.button, "chroma between").hash(hasher);
        }
        // M9.182: and one whose colours the media readers read otherwise now in other colours.
        let read_otherwise = |asset: &disccraft_project::Asset| {
            disccraft_transcode::colours_read_otherwise(&asset.media_file())
        };
        if project
            .assets
            .get(&source.asset)
            .is_some_and(read_otherwise)
        {
            (thumbnail.button, "colours read otherwise").hash(hasher);
        }
        // M6.1282: on a DVD it is the title's whole frame, the bars beside the picture too.
        if !source.still && crate::thumbnails::dvd_title(project, source).is_some() {
            (thumbnail.button, "the title's frame").hash(hasher);
        }
        // M6.863: a button's video was the timeline's first whatever clip plays at the chapter, from its file's head.
        let before = source.on_timeline.and_then(|(timeline, time)| {
            let first = project.timeline(timeline)?.video;
            Some((first, time, None))
        });
        let now = (source.asset, source.start, source.end);
        if before.is_some_and(|before| before != now) {
            (thumbnail.button, "its clip").hash(hasher);
        }
        // M6.957: one that starts again in the menu did so by the seconds, not after a whole number of frames.
        if plays && crate::thumbnails::starts_again(project, &thumbnail, f64::from(seconds)) {
            (thumbnail.button, "whole plays").hash(hasher);
        }
        // M6.958: it was drawn a whole frame at a time.
        let moves = || {
            let asset = project.assets.get(&source.asset)?;
            disccraft_transcode::kept_fields(&asset.media_file(), rate)
        };
        if plays && !source.still && matches!(rate, (30_000, 1001) | (25, 1)) && moves().is_some() {
            (thumbnail.button, "its fields").hash(hasher);
        }
        // M6.1167: of a film in more pictures than its own, some were shown twice and others left out.
        let is_film = |asset: &disccraft_project::Asset| {
            disccraft_transcode::has_film_in_more_pictures(&asset.media_file(), rate, interlaced)
        };
        if plays && !source.still && project.assets.get(&source.asset).is_some_and(is_film) {
            (thumbnail.button, "film in more pictures").hash(hasher);
            // M6.1195: and some of its first pictures were the file's at their times.
            let path = project
                .assets
                .get(&source.asset)
                .map(|asset| asset.media_file());
            if path.is_some_and(|path| disccraft_transcode::film_is_told_late(&path)) {
                (thumbnail.button, "film from its start").hash(hasher);
            }
        }
    }
}

/// The video thumbnails of `menu`, each from the clip that plays at its chapter.
fn menu_thumbnails(project: &Project, menu: &Menu) -> Vec<disccraft_project::MenuThumbnail> {
    project.menu_thumbnails(menu, &|video| crate::prepare::video_frames(project, video))
}

/// The videos that play in `menu`: its background's and its motion buttons'.
fn menu_videos<'a>(project: &'a Project, menu: &Menu) -> Vec<&'a disccraft_project::Asset> {
    let background = match &menu.background {
        MenuBackground::Video { asset, .. } => Some(*asset),
        _ => None,
    };
    let buttons = menu_thumbnails(project, menu)
        .into_iter()
        .filter(|thumbnail| !thumbnail.source.still && !thumbnail.kept)
        .map(|thumbnail| thumbnail.source.asset);
    background
        .into_iter()
        .chain(buttons)
        .filter_map(|asset| project.assets.get(&asset))
        .collect()
}

/// Changed when the motion menus' encoding changes, so that older plays in a cache are not taken. M6.1564: the test of
/// `menus/pinned.rs` fails when a motion menu's play is another and this was not raised.
const MOTION_CACHE_VERSION: u32 = 1;

/// The motion menu `menu` rendered into `cache_dir` (File ▸ Render ▸ Motion Menu, or a build), when it is there and
/// still the menu as it is: its MPEG-2 video. M6.334: the project preview plays it, as Encore's preview plays a motion
/// menu (its motion buttons too) once it is rendered.
#[must_use]
pub fn rendered_motion_menu(
    project: &Project,
    menu: disccraft_project::MenuId,
    cache_dir: &Path,
) -> Option<std::path::PathBuf> {
    let found = project.menu(menu)?;
    if !found.is_motion() {
        return None;
    }
    let context = MenuContext::new(project, cache_dir);
    // M6.1672: where the name of the project's menu points, else one kept by an earlier version under that name.
    let pointed = motion_pointer(&context, found, None, None)
        .as_deref()
        .and_then(made::pointed_to)
        .map(|made| made_paths(cache_dir, made));
    [pointed, motion_cache_path(&context, found, None)]
        .into_iter()
        .flatten()
        .find(|(video, marker)| video.is_file() && marker.is_file())
        .map(|(video, _)| video)
}

/// The motion menu `menu` of an HD Blu-ray disc whose menus are encoded with `options`, rendered into `cache_dir`
/// (File ▸ Render ▸ Motion Menu, or a build) and still the menu as it is: its pictures as a transport stream, for the
/// project preview to play (M6.387).
#[must_use]
pub fn rendered_hd_motion_menu(
    project: &Project,
    menu: disccraft_project::MenuId,
    cache_dir: &Path,
    options: &disccraft_transcode::hd::HdOptions,
) -> Option<std::path::PathBuf> {
    let found = project.menu(menu)?;
    if !found.is_motion() {
        return None;
    }
    let context = MenuContext::new(project, cache_dir);
    // M6.1672: as `rendered_motion_menu`.
    let pointed = motion_pointer(&context, found, Some(options), None)
        .as_deref()
        .and_then(made::pointed_to)
        .map(|made| hd_cache::HdMotionCache::new(cache_dir, &made.name("motion-hd-")));
    [pointed, hd_motion_cache(&context, found, options, None)]
        .into_iter()
        .flatten()
        .find(hd_cache::HdMotionCache::is_ready)
        .map(|cache| cache.stream)
}

/// File ▸ Render ▸ Motion Menu: encodes the motion menus (`only`: one of them) into `cache_dir`, where a build
/// with that cache then takes them. Returns how many were made or found ready.
///
/// # Errors
///
/// As [`encode_motion_menu`].
pub fn render_motion_menus(
    project: &Project,
    cache_dir: &Path,
    only: Option<disccraft_project::MenuId>,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<usize, DvdError> {
    render_motion_menus_with(project, only, progress, &mut |menu| {
        encode_motion_menu(project, menu, cache_dir).map(|_| ())
    })
}

/// [`render_motion_menus`] for an HD Blu-ray disc whose menus are encoded with `options` (M6.387).
///
/// # Errors
///
/// As [`encode_hd_motion_menu`].
pub fn render_hd_motion_menus(
    project: &Project,
    cache_dir: &Path,
    only: Option<disccraft_project::MenuId>,
    options: &disccraft_transcode::hd::HdOptions,
    progress: &mut dyn FnMut(&str, f32),
) -> Result<usize, DvdError> {
    render_motion_menus_with(project, only, progress, &mut |menu| {
        encode_hd_motion_menu(project, menu, cache_dir, options).map(|_| ())
    })
}

/// Encodes the motion menus (`only`: one of them) with `encode`, saying how far it is.
fn render_motion_menus_with(
    project: &Project,
    only: Option<disccraft_project::MenuId>,
    progress: &mut dyn FnMut(&str, f32),
    encode: &mut dyn FnMut(&Menu) -> Result<(), DvdError>,
) -> Result<usize, DvdError> {
    let menus: Vec<&Menu> = project
        .menus
        .values()
        .filter(|menu| menu.is_motion() && only.is_none_or(|id| menu.id == id))
        .collect();
    for (index, menu) in menus.iter().enumerate() {
        crate::prepare::check_stop()?;
        // `as` is exact for the menu counts a project holds.
        progress(&menu.name, index as f32 / menus.len().max(1) as f32);
        encode(menu)?;
        progress(&menu.name, 1.0);
    }
    Ok(menus.len())
}

/// Where a moving menu's pictures come from. (How long they are: [`PlayOnDisc`].)
#[derive(Clone, Copy)]
enum MotionSource<'a> {
    /// The start of a video file.
    Video { path: &'a Path },
    /// The menu's still picture (with its motion buttons playing).
    Still,
}

fn motion_source<'a>(project: &'a Project, menu: &Menu) -> Result<MotionSource<'a>, DvdError> {
    let MenuBackground::Video { asset, .. } = &menu.background else {
        return Ok(MotionSource::Still);
    };
    let asset = project
        .assets
        .get(asset)
        .ok_or_else(|| invalid_menu(menu, "missing video asset"))?;
    Ok(MotionSource::Video {
        path: Path::new(asset.path.as_str()),
    })
}

fn menu_audio_path<'a>(project: &'a Project, menu: &Menu) -> Result<&'a Path, DvdError> {
    let asset = menu
        .audio
        .and_then(|id| project.assets.get(&id))
        .ok_or_else(|| invalid_menu(menu, "missing menu audio asset"))?;
    Ok(Path::new(asset.path.as_str()))
}

/// The menu audio as 48 kHz 16-bit stereo LPCM, cut or padded with silence to `seconds`.
fn menu_audio(
    context: &MenuContext<'_>,
    menu: &Menu,
    seconds: f64,
) -> Result<Option<MenuSound>, DvdError> {
    if menu.audio.is_none() {
        return Ok(None);
    }
    let source = menu_audio_path(context.project, menu)?;
    let dir = context.cache_dir;
    std::fs::create_dir_all(dir).map_err(|err| crate::io_error(dir, err))?;
    // M6.1657: named by the sound and its length, and made once. Before, by the menu's number alone: every build made it
    // again, and two projects with one cache wrote over each other's.
    let samples = (seconds.max(0.0) * 48_000.0).round() as u64;
    let name = format!(
        "{}.menu{samples}.wav",
        crate::prepare::decoded_sound_key(source)?
    );
    let wav = crate::cache::file(dir, &name);
    let lock = crate::cache::making(&wav);
    let _alone = crate::cache::alone(&lock);
    if !wav.is_file() {
        let part = crate::cache::file(dir, &format!("{name}.{}.part", crate::prepare::part_tag()));
        let made = disccraft_transcode::transcode_audio(source, &part, Some(seconds))
            .map_err(|err| unsupported_menu(menu, err))
            .and_then(|_| {
                disccraft_project::finish_file(&part, &wav)
                    .map_err(|err| crate::io_error(&wav, err))
            });
        if let Err(err) = made {
            let _ = std::fs::remove_file(&part);
            return Err(err);
        }
    }
    MenuSound::open(&wav).map(Some)
}

/// How long one play of a menu over its background `video` is, for a loop of `seconds`: a video that ends within the
/// loop's last second ends it (M6.1145: the loop is in whole seconds, and the last picture stood still for the rest).
/// A sound of the menu's own is not cut for that.
pub(crate) fn background_seconds(
    project: &Project,
    menu: &Menu,
    video: disccraft_project::AssetId,
    seconds: u32,
) -> f64 {
    let whole = f64::from(seconds);
    if menu.audio.is_some_and(|audio| audio != video) {
        return whole;
    }
    let rate = project.settings.frame_rate().as_f64();
    crate::prepare::video_frames(project, video)
        // `as` is exact: a length in frames.
        .map(|frames| frames as f64 / rate)
        .filter(|length| *length > 0.0 && *length < whole && whole - *length < 1.0)
        .unwrap_or(whole)
}

/// M6.1656: whether a play of `menu` goes on past the end of its background video, where it is black (as Encore CS6's:
/// docs/encore-behavior.md 9.151).
fn goes_past_its_video(project: &Project, menu: &Menu) -> bool {
    let MenuBackground::Video { asset, seconds, .. } = &menu.background else {
        return false;
    };
    let rate = project.settings.frame_rate().as_f64();
    let play = background_seconds(project, menu, *asset, *seconds);
    // `as` is exact: a length in frames.
    crate::prepare::video_frames(project, *asset)
        .is_some_and(|frames| (frames as f64 + 0.5) / rate < play)
}

/// The loop a menu gets with `video` as its background: the video's length, as Encore sets it (M6.1145), in whole seconds
/// (of the disc's frames, so that 300 frames of 29.97 are 10), at least one and at most [`MAX_MOVING_MENU_SECONDS`]
/// (M6.1401: it was 30). `None` when its length cannot be read.
#[must_use]
pub fn loop_seconds(project: &Project, video: disccraft_project::AssetId) -> Option<u32> {
    let frames = crate::prepare::video_frames(project, video).filter(|frames| *frames > 0)?;
    // 24, 25 or 30 frames a second of timecode.
    let nominal = project.settings.frame_rate().as_f64().round().max(1.0);
    // `as` saturates.
    let seconds = (frames as f64 / nominal).ceil() as u32;
    Some(seconds.clamp(1, MAX_MOVING_MENU_SECONDS))
}

/// Convert a duration in seconds to a frame count for the disc standard.
fn frame_count(seconds: f64, standard: Standard) -> Result<u64, DvdError> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(invalid("motion menu duration invalid"));
    }

    let rounded = match standard {
        Standard::Ntsc => (seconds * NTSC_FPS_NUM / NTSC_FPS_DEN).round(),
        Standard::Pal => (seconds * PAL_FPS).round(),
    };

    if !rounded.is_finite() {
        return Err(invalid("motion menu frame count out of range"));
    }

    if !(0.0..=MOST_FRAMES as f64).contains(&rounded) {
        return Err(invalid("motion menu frame count out of range"));
    }
    let frames = rounded as u64;
    if frames == 0 {
        return Err(invalid("motion menu has no frames"));
    }

    Ok(frames)
}

/// Map the IFO standard to the transcoder standard.
fn transcode_standard(standard: Standard) -> TranscodeStandard {
    match standard {
        Standard::Ntsc => TranscodeStandard::Ntsc,
        Standard::Pal => TranscodeStandard::Pal,
    }
}

/// The settings of one moving menu's PGC.
struct MotionPgc {
    vob_id: u16,
    standard: Standard,
    palette: [u32; 16],
    /// Whether the VOB carries the menu audio stream.
    audio: bool,
    /// Whether it carries a letterbox subpicture stream ([`has_letterbox`]).
    letterbox: bool,
}

/// Build the motion menu PGC and VMGM cell data.
fn build_motion_pgc(
    menu: &Menu,
    (nav_menu, loops): (&MenuNav, disccraft_project::MenuLoops),
    settings: &MotionPgc,
    layout: &VobsLayout,
) -> Result<MenuBuild, DvdError> {
    let MotionPgc {
        vob_id,
        standard,
        palette,
        audio,
        letterbox,
    } = *settings;
    if layout.cells.is_empty() {
        return Err(invalid_menu(menu, "missing motion cell layout"));
    }

    let vobu_starts: Vec<u32> = layout.vobus.iter().map(|vobu| vobu.start_sector).collect();
    if vobu_starts.is_empty() {
        return Err(invalid_menu(menu, "missing motion VOBU starts"));
    }

    // One cell and program, or two (intro and loop) when the menu has a loop point.
    let mut cells = Vec::with_capacity(layout.cells.len());
    let mut addresses = Vec::with_capacity(layout.cells.len());
    let mut total = 0u64;
    for (index, cell_layout) in layout.cells.iter().enumerate() {
        let start = u64::from(cell_layout.start_ptm);
        let end = u64::from(cell_layout.end_ptm);
        let duration = end
            .checked_sub(start)
            .ok_or_else(|| invalid_menu(menu, "menu duration underflow"))?;
        total = total.saturating_add(duration);
        cells.push(Cell {
            vob_id,
            cell_id: cell_layout.cell_id,
            stc_discontinuity: index == 0,
            seamless: index != 0,
            still_time: 0,
            playback_time: BcdTime::from_90k(duration, standard),
            first_sector: cell_layout.first_sector,
            last_vobu_start: cell_layout.last_vobu_start,
            last_sector: cell_layout.last_sector,
            command: 0,
        });
        addresses.push(CellAddress {
            vob_id,
            cell_id: cell_layout.cell_id,
            first_sector: cell_layout.first_sector,
            last_sector: cell_layout.last_sector,
        });
    }
    let playback_time = BcdTime::from_90k(total, standard);
    let loop_program = u8::try_from(cells.len()).unwrap_or(1).min(2);

    // Encore's ループ回数: forever (back to itself), once (then the end action), or so many times (a counter in
    // GPRM8). Without an end action, "once" holds the last picture and a count loops forever.
    // The later plays go back with LinkPGN (to program 2 from a loop point, else program 1): the pre commands do not
    // run again, so the count and the viewer's highlighted button stay.
    let loop_back = VmCommand(disccraft_nav::link_pgn(loop_program, 0));
    let mut pre = vm_commands(&nav_menu.pre);
    let mut still = 0;
    let post = match (loops, nav_menu.post.is_empty()) {
        (disccraft_project::MenuLoops::Once, true) => {
            still = 0xFF;
            Vec::new()
        }
        (disccraft_project::MenuLoops::Once, false) => vm_commands(&nav_menu.post),
        (disccraft_project::MenuLoops::Times(times), false) => {
            let (loop_pre, loop_post) =
                disccraft_nav::counted_loop_to_program(times, loop_program, &nav_menu.post);
            // After the menu's own: its first lines pick the highlighted button.
            pre.extend(vm_commands(&loop_pre));
            vm_commands(&loop_post)
        }
        _ => vec![loop_back],
    };
    if let Some(last) = cells.last_mut() {
        last.still_time = still;
    }
    let programs: Vec<u8> = (1..=u8::try_from(cells.len()).unwrap_or(1)).collect();

    let pgc = Pgc {
        prohibited_ops: nav_menu.prohibited_ops | crate::UOP_TIME_PLAY,
        playback_time,
        audio_streams: u8::from(audio),
        subpicture_streams: 1,
        letterbox_subpictures: letterbox,
        program_entry_cells: programs,
        cells,
        pre,
        post,
        cell_commands: Vec::new(),
        palette,
        ..Pgc::default()
    };

    Ok((
        MenuPgc {
            title_menu: nav_menu.title_menu,
            pgc,
        },
        addresses,
        vobu_starts,
    ))
}

/// Whether a menu also has highlights for its picture letterboxed on a 4:3 television (a second button group and
/// subpicture stream): a 16:9 menu of 18 buttons or fewer, as Encore writes one. Encore turns a 16:9 menu's buttons
/// past 18 into objects; DiscCraft keeps them in one group, and the project check warns.
pub(crate) fn has_letterbox(project: &Project, menu: &Menu, rendered: &RenderedMenu) -> bool {
    project.menu_wide_on_disc(menu)
        && (1..=LETTERBOX_MOST_BUTTONS).contains(&rendered.buttons.len())
}

/// Where line `line` of a 16:9 frame `height` lines tall lies on a 4:3 television's letterboxed picture: three
/// quarters of the way down, under a bar an eighth of the height (60 lines NTSC, 72 PAL), to the nearest line
/// (Encore's letterbox button group: 303 is 287, 322 is 302).
pub(crate) fn letterbox_line(line: u16, height: u16) -> u16 {
    let value = (u32::from(height) / 2 + 3 * u32::from(line) + 2) / 4;
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// Encode the highlight layer as a forced DVD subpicture unit.
fn encode_menu_spu(rendered: &RenderedMenu) -> Result<Vec<u8>, DvdError> {
    let layer = &rendered.highlight;
    let bitmap = Bitmap {
        width: layer.width,
        height: layer.height,
        pixels: layer.pixels.clone(),
    };
    encode_highlight(rendered, bitmap, layer.y)
}

/// Encode the highlight layer squeezed onto the letterboxed picture: each line goes where [`letterbox_line`] puts
/// it, and two lines landing on one keep the highlight of either (a thin frame or underline is not lost).
fn encode_letterbox_spu(rendered: &RenderedMenu) -> Result<Vec<u8>, DvdError> {
    let layer = &rendered.highlight;
    let width = usize::from(layer.width);
    let top = letterbox_line(layer.y, rendered.height);
    let last = layer
        .y
        .saturating_add(layer.height.saturating_sub(1))
        .min(rendered.height.saturating_sub(1));
    let height = letterbox_line(last, rendered.height)
        .saturating_sub(top)
        .saturating_add(1);
    let mut pixels = vec![0u8; width.saturating_mul(usize::from(height))];
    for (row, line) in layer.pixels.chunks_exact(width.max(1)).enumerate() {
        let source = u16::try_from(row).map_or(u16::MAX, |row| layer.y.saturating_add(row));
        if source > last {
            break;
        }
        let at = usize::from(letterbox_line(source, rendered.height).saturating_sub(top));
        let start = at.saturating_mul(width);
        if let Some(target) = pixels.get_mut(start..start.saturating_add(width)) {
            for (out, &value) in target.iter_mut().zip(line) {
                *out = (*out).max(value);
            }
        }
    }
    let bitmap = Bitmap {
        width: layer.width,
        height,
        pixels,
    };
    encode_highlight(rendered, bitmap, top)
}

/// M6.1375: cuts what of `bitmap`, at (`x`, `y`), is past a frame of `width` by `height` (a button there: Project Check
/// tells it, and Ignore and Continue builds the menu), and gives the place of the rest: one clear pixel in the frame's
/// corner when all of it is, and for a menu without buttons.
fn on_the_frame(
    bitmap: &mut Bitmap,
    (x, y): (u16, u16),
    (width, height): (u16, u16),
) -> (u16, u16) {
    let seen = (
        bitmap.width.min(width.saturating_sub(x)),
        bitmap.height.min(height.saturating_sub(y)),
    );
    if seen.0 == 0 || seen.1 == 0 {
        *bitmap = Bitmap {
            width: 1,
            height: 1,
            pixels: vec![0],
        };
        return (0, 0);
    }
    if seen == (bitmap.width, bitmap.height) {
        return (x, y);
    }
    let rows = bitmap.pixels.chunks_exact(usize::from(bitmap.width));
    let rows = rows.take(usize::from(seen.1));
    let pixels = rows.flat_map(|row| row.iter().take(usize::from(seen.0)).copied());
    *bitmap = Bitmap {
        width: seen.0,
        height: seen.1,
        pixels: pixels.collect(),
    };
    (x, y)
}

/// Encode a highlight bitmap whose top line is `y` (its left edge is the layer's) as a forced subpicture unit.
fn encode_highlight(
    rendered: &RenderedMenu,
    mut bitmap: Bitmap,
    y: u16,
) -> Result<Vec<u8>, DvdError> {
    let expected = usize::from(bitmap.width)
        .checked_mul(usize::from(bitmap.height))
        .ok_or_else(|| invalid("highlight size overflow"))?;

    if bitmap.pixels.len() != expected {
        return Err(invalid("highlight pixel count mismatch"));
    }

    let (x, y) = on_the_frame(
        &mut bitmap,
        (rendered.highlight.x, y),
        (rendered.width, rendered.height),
    );
    // A subpicture covers at most 478 lines (NTSC) / 573 (PAL).
    crate::fit_subpicture(&mut bitmap, y, rendered.height);

    // Outside the selected / activated button, the frame shows in the normal colour (Encore's 標準グループ;
    // contrast 0 by default, so nothing is seen). The layer covers the buttons only, so it is shown where it
    // lies on the screen (the highlight rectangles of the HLI are screen positions).
    let params = SpuParams {
        x,
        y,
        colors: rendered.normal_entries,
        alpha: rendered.normal_contrasts,
        forced: true,
        stop_delay: None,
    };

    encode_spu(&bitmap, &params).map_err(|err| invalid(&err.to_string()))
}

/// Build highlight information for one menu VOBU, its button group for the menu's picture on the disc (wide, or
/// normal on a 4:3 menu); with `letterbox`, a second button group for the letterboxed picture (the same buttons, their
/// lines where [`letterbox_line`] puts them). Each button's rectangle ends a pixel past its last column and line, as
/// Encore writes it (M6.1366: a button over x 100 to 299 is 100 to 300), inside the frame. M6.1375: `None` for a menu
/// without buttons, and of a menu with more buttons than a DVD's page holds, those it holds
/// ([`Project::buttons_on_disc`]), as Encore CS6's.
fn build_hli(
    project: &Project,
    menu: &Menu,
    nav_menu: &MenuNav,
    rendered: &RenderedMenu,
    letterbox: bool,
) -> Result<Option<Hli>, DvdError> {
    let count = nav_menu.buttons.len();
    if count != project.buttons_on_disc(menu).len() || rendered.buttons.len() < count {
        return Err(invalid("button command count mismatch"));
    }
    if count == 0 {
        return Ok(None);
    }

    let buttons = nav_menu
        .buttons
        .iter()
        .zip(rendered.buttons.iter())
        .enumerate()
        .map(|(index, (command, geometry))| {
            let (auto, group) = menu.buttons.get(index).map_or((false, 1), |button| {
                (button.auto_activate, button.highlight_group)
            });
            let own = u8::try_from(index.saturating_add(1)).unwrap_or(1);
            let last = (
                rendered.width.saturating_sub(1),
                rendered.height.saturating_sub(1),
            );
            hli_button(*command, geometry, (auto, group), (own, count), last)
        })
        .collect::<Vec<_>>();
    let boxed = if letterbox {
        buttons
            .iter()
            .map(|button| HliButton {
                y1: letterbox_line(button.y1, rendered.height),
                y2: letterbox_line(button.y2, rendered.height),
                ..button.clone()
            })
            .collect()
    } else {
        Vec::new()
    };

    // (M6.1391: buttons added after the offset was set can take it past the page's 36 numbers, at which the build stopped.)
    let free = MAX_BUTTONS.saturating_sub(count);
    let button_offset = menu.button_offset.min(u8::try_from(free).unwrap_or(0));
    // No forced button: the menu's pre commands highlight its own button or the one a link asked for, and a motion
    // menu's later plays keep the viewer's (SPRM8).
    Ok(Some(Hli {
        start_ptm: 0,
        buttons,
        letterbox: boxed,
        // M6.1312: a 4:3 menu's button group is for normal, as the format asks and Encore writes (BTN_MD `0x1000`).
        wide: project.menu_wide_on_disc(menu),
        default_button: 0,
        button_offset,
        color_sets: rendered.color_sets,
    }))
}

/// The button that a route from button `own` to `target` leads to on a page of `count`: itself, for nowhere (0) and for a
/// button that is not on it.
pub(crate) fn staying(target: u8, own: u8, count: usize) -> u8 {
    if target == 0 || usize::from(target) > count {
        own
    } else {
        target
    }
}

/// Convert one rendered button geometry and VM command to HLI (`auto_action`, its highlight `group`).
/// `own` is the button's own number of `count`: a route to nowhere (0: a lone button, or "no move" set by hand; M6.1375: a
/// button the disc has no room for) stays on the button, as DVD needs a button number there. The rectangle ends a pixel
/// past the button's last column and line (Encore CS6, M6.1366, docs/encore-behavior.md 9.99), at most the frame's `last`
/// column and line.
fn hli_button(
    command: [u8; 8],
    geometry: &ButtonGeometry,
    (auto_action, group): (bool, u8),
    (own, count): (u8, usize),
    last: (u16, u16),
) -> HliButton {
    let stay = |target: u8| staying(target, own, count);
    let past = |end: u16, start: u16, last: u16| end.saturating_add(1).min(last).max(start);
    // (M6.1375: a button past the frame's edge is at it, as small as Encore's smallest, 6 by 6.)
    let at_most = |start: u16, last: u16| start.min(last.saturating_sub(6));
    let (x1, y1) = (at_most(geometry.x1, last.0), at_most(geometry.y1, last.1));
    HliButton {
        x1,
        y1,
        x2: past(geometry.x2, x1, last.0),
        y2: past(geometry.y2, y1, last.1),
        color_set: group.clamp(1, 3),
        auto_action,
        up: stay(geometry.up),
        down: stay(geometry.down),
        left: stay(geometry.left),
        right: stay(geometry.right),
        command,
    }
}

/// Map the IFO standard to the still-picture encoder standard.
fn still_standard(standard: Standard) -> StillStandard {
    match standard {
        Standard::Ntsc => StillStandard::Ntsc,
        Standard::Pal => StillStandard::Pal,
    }
}

/// Ensure the elementary stream ends with a sequence end code.
fn ensure_sequence_end(data: &mut Vec<u8>) {
    if !data.ends_with(&SEQUENCE_END) {
        data.extend_from_slice(&SEQUENCE_END);
    }
}

/// Writes the menus that `build` makes to `path` (`VIDEO_TS.VOB`, or a title set's `VTS_xx_0.VOB`) and gives its sectors:
/// none, and no file, when no menu has a cell there.
fn write_menu_vob(
    path: &Path,
    build: &mut dyn FnMut(&mut MenuSink<'_>) -> Result<(), DvdError>,
) -> Result<u32, DvdError> {
    let failed = |err| crate::io_error(path, err);
    let mut file = disccraft_project::retried(path, || File::create(path)).map_err(failed)?;
    let mut sink = SeekSink::new(&mut file);
    let built = build(&mut sink).and_then(|()| sink.finish().map_err(failed));
    let sectors = sink.sectors();
    let built = built.and_then(|()| {
        if sectors > VOB_FILE_MAX_SECTORS {
            return Err(invalid(
                "the menus take more than the 1 GB a DVD's file of them holds",
            ));
        }
        // (Sectors that were taken back may be after the last one.)
        file.set_len(sector_bytes(sectors)).map_err(failed)
    });
    if built.is_err() || sectors == 0 {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    built.map(|()| sectors)
}

/// What `sectors` of a VOB file take, bytes.
fn sector_bytes(sectors: u32) -> u64 {
    u64::from(sectors).saturating_mul(SECTOR as u64)
}

/// Convert a menu index to its one-based VOB id.
fn menu_vob_id(index: usize) -> Result<u16, DvdError> {
    let value = index
        .checked_add(1)
        .ok_or_else(|| invalid("menu index overflow"))?;

    u16::try_from(value).map_err(|_| invalid("too many menus"))
}

/// Create an invalid-input error.
fn invalid(msg: &str) -> DvdError {
    DvdError::Invalid(msg.to_string())
}

/// Create an invalid-input error with menu context.
fn invalid_menu(menu: &Menu, message: impl std::fmt::Display) -> DvdError {
    DvdError::Invalid(format!("menu {}: {message}", menu.name))
}

/// Create an unsupported-input error with menu context.
fn unsupported_menu(menu: &Menu, message: impl std::fmt::Display) -> DvdError {
    DvdError::Unsupported(format!("menu {}: {message}", menu.name))
}

/// Create a mux error with menu context.
fn mux_menu_error(menu: &Menu, message: impl std::fmt::Display) -> DvdError {
    DvdError::Mux(format!("menu {}: {message}", menu.name))
}

#[cfg(test)]
mod tests {
    use super::{encode_letterbox_spu, encode_menu_spu, frame_count, letterbox_line};
    use crate::DvdError;
    use disccraft_ifo::Standard;

    #[test]
    fn frame_count_for_standards() -> Result<(), DvdError> {
        assert_eq!(frame_count(10.0, Standard::Ntsc)?, 300);
        assert_eq!(frame_count(10.0, Standard::Pal)?, 250);
        Ok(())
    }

    #[test]
    fn the_normal_colour_is_the_subpicture_colour() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = disccraft_project::Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(menu, "Play".to_owned(), None, disccraft_project::Link::Stop)?;
        let mut menu = project.menu(menu).ok_or("menu")?.clone();
        let mut rendered = disccraft_menu::render_menu(&project, &menu)?;
        let hidden = disccraft_spu::decode_spu(&encode_menu_spu(&rendered)?)?;
        assert_eq!(hidden.params.alpha, [0, 0, 0, 0]);
        // A button down to the frame's last line: the subpicture stops at line 478.
        if let Some(button) = project
            .menu_mut(menu.id)
            .and_then(|m| m.buttons.first_mut())
        {
            button.rect = disccraft_project::Rect {
                x: 100,
                y: 440,
                w: 200,
                h: 40,
            };
        }
        let low = project.menu(menu.id).ok_or("menu")?.clone();
        let low_rendered = disccraft_menu::render_menu(&project, &low)?;
        let low_spu = disccraft_spu::decode_spu(&encode_menu_spu(&low_rendered)?)?;
        assert_eq!(
            u32::from(low_spu.params.y) + u32::from(low_spu.bitmap.height),
            478
        );
        // The subpicture lies over the buttons, where the highlight layer is.
        assert_ne!((rendered.highlight.x, rendered.highlight.y), (0, 0));
        assert_eq!(
            (hidden.params.x, hidden.params.y),
            (rendered.highlight.x, rendered.highlight.y)
        );
        let mut set = menu.color_set_or_default();
        set.normal = disccraft_project::NormalColor {
            color: [9, 9, 9],
            opacity: 60,
        };
        menu.color_set = Some(set);
        rendered = disccraft_menu::render_menu(&project, &menu)?;
        let shown = disccraft_spu::decode_spu(&encode_menu_spu(&rendered)?)?;
        assert_eq!(shown.params.colors[1], disccraft_menu::NORMAL_PALETTE_ENTRY);
        assert_eq!(shown.params.alpha, [0, 9, 0, 0]);
        Ok(())
    }

    /// Encore's letterbox button group (a 16:9 NTSC menu): lines 303 / 312 / 322 / 410 / 417 are 287 / 294 / 302 /
    /// 368 / 373; a PAL frame's bar is 72 lines.
    #[test]
    fn letterbox_lines_are_encores() {
        let lines = [303, 312, 322, 410, 417].map(|line| letterbox_line(line, 480));
        assert_eq!(lines, [287, 294, 302, 368, 373]);
        assert_eq!(letterbox_line(0, 576), 72);
        assert_eq!(letterbox_line(575, 576), 503);
    }

    /// M6.1366: a button's highlight rectangle ends a pixel past its last column and line, as Encore CS6 writes it
    /// (docs/encore-behavior.md 9.99: a button over x 101 to 299 and y 51 to 91 is 101..300, 51..92), the frame's last
    /// column and line at most; the letterbox group takes those lines three quarters down under the bar (51..92 is
    /// 98..129). The subpicture (where it lies and its pixels) and the routes are the rendered menu's, as before.
    #[test]
    fn a_highlight_ends_a_pixel_past_the_button() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = disccraft_project::Project::default();
        let id = project.add_menu(None)?;
        let rects = [
            (101, 51, 199, 41),
            (600, 200, 120, 40),
            (100, 440, 200, 40),
            (0, 0, 80, 30),
        ];
        for (x, y, w, h) in rects {
            let rect = disccraft_project::Rect { x, y, w, h };
            project.add_button(
                id,
                "Play".to_owned(),
                Some(rect),
                disccraft_project::Link::Stop,
            )?;
        }
        project.menu_mut(id).ok_or("menu")?.widescreen = true;
        let menu = project.menu(id).ok_or("menu")?.clone();
        let rendered = disccraft_menu::render_menu(&project, &menu)?;
        let nav = disccraft_nav::MenuNav {
            menu: id,
            pgcn: 1,
            pre: Vec::new(),
            buttons: vec![[0; 8]; rects.len()],
            post: Vec::new(),
            title_menu: false,
            prohibited_ops: 0,
        };
        let hli = super::build_hli(&project, &menu, &nav, &rendered, true)?;
        let hli = hli.ok_or("no highlights")?;
        let boxes = |buttons: &[disccraft_psmux::mux::hli::HliButton]| {
            buttons
                .iter()
                .map(|b| (b.x1, b.y1, b.x2, b.y2))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            boxes(&hli.buttons),
            [
                (101, 51, 300, 92),
                (600, 200, 719, 240),
                (100, 440, 300, 479),
                (0, 0, 80, 30)
            ]
        );
        assert_eq!(
            boxes(&hli.letterbox),
            [
                (101, 98, 300, 129),
                (600, 210, 719, 240),
                (100, 390, 300, 419),
                (0, 60, 80, 83)
            ]
        );
        // The routes are the rendered menu's.
        for (button, geometry) in hli.buttons.iter().zip(&rendered.buttons) {
            let routes = [geometry.up, geometry.down, geometry.left, geometry.right];
            for (route, own) in [button.up, button.down, button.left, button.right]
                .into_iter()
                .zip(routes)
            {
                assert!(route == own || own == 0, "{route} {own}");
            }
        }
        // The subpicture lies where the highlight layer is, its last line the layer's.
        let spu = disccraft_spu::decode_spu(&encode_menu_spu(&rendered)?)?;
        let layer = &rendered.highlight;
        assert_eq!((spu.params.x, spu.params.y), (layer.x, layer.y));
        assert_eq!(spu.bitmap.width, layer.width);
        Ok(())
    }

    /// M6.1375 (docs/encore-behavior.md 9.98): what Project Check has against a menu's buttons does not stop its build, as
    /// Encore CS6's: a button past the frame's edge is cut there, of forty buttons the first 36 can be pressed (a route to
    /// one of the others stays), and a menu without a button has a clear subpicture and no highlights.
    #[test]
    fn a_menu_is_built_whatever_its_buttons_are() -> Result<(), Box<dyn std::error::Error>> {
        use disccraft_project::{Link, Rect};
        let made = |rects: &[Rect]| -> Result<_, Box<dyn std::error::Error>> {
            let mut project = disccraft_project::Project::default();
            let id = project.add_menu(None)?;
            let _ = project.add_button(id, "Play".to_owned(), None, Link::Stop)?;
            let menu = project.menu_mut(id).ok_or("menu")?;
            let button = menu.buttons.first().ok_or("button")?.clone();
            let buttons = rects.iter().map(|rect| disccraft_project::Button {
                rect: *rect,
                ..button.clone()
            });
            menu.buttons = buttons.collect();
            menu.button_offset = 10;
            let menu = menu.clone();
            let rendered = disccraft_menu::render_menu(&project, &menu)?;
            let nav = disccraft_nav::MenuNav {
                menu: id,
                pgcn: 1,
                pre: Vec::new(),
                buttons: vec![[0; 8]; project.buttons_on_disc(&menu).len()],
                post: Vec::new(),
                title_menu: false,
                prohibited_ops: 0,
            };
            let hli = super::build_hli(&project, &menu, &nav, &rendered, false)?;
            Ok((
                hli,
                disccraft_spu::decode_spu(&encode_menu_spu(&rendered)?)?,
            ))
        };
        let rect = |x, y, w, h| Rect { x, y, w, h };

        let (hli, spu) = made(&[rect(640, 100, 200, 60), rect(800, 500, 100, 60)])?;
        let hli = hli.ok_or("no highlights")?;
        assert_eq!(hli.button_offset, 10);
        let buttons = hli.buttons;
        let boxes = buttons.iter().map(|b| (b.x1, b.y1, b.x2, b.y2));
        assert_eq!(
            boxes.collect::<Vec<_>>(),
            [(640, 100, 719, 160), (713, 473, 719, 479)]
        );
        let (x, width) = (spu.params.x, spu.bitmap.width);
        assert!(x + width <= 720, "{x} {width}");

        let many: Vec<Rect> = (0..40u16)
            .map(|index| rect(40 + 160 * (index % 4), 20 + 44 * (index / 4), 120, 30))
            .collect();
        let (hli, _) = made(&many)?;
        let hli = hli.ok_or("no highlights")?;
        // (M6.1391: the numbers of its buttons end at 36, which an offset set when it had fewer passed.)
        assert_eq!(hli.button_offset, 0);
        let buttons = hli.buttons;
        assert_eq!(buttons.len(), 36);
        for (index, button) in buttons.iter().enumerate() {
            for route in [button.up, button.down, button.left, button.right] {
                assert!((1..=36).contains(&route), "{index} {route}");
            }
        }
        // (The button under the 33rd is the 37th.)
        assert_eq!(buttons.get(32).map(|button| button.down), Some(33));

        let (hli, spu) = made(&[])?;
        assert!(hli.is_none());
        assert_eq!(spu.bitmap.pixels, [0]);
        Ok(())
    }

    /// The letterbox subpicture is the highlight squeezed to three quarters of its height under the bar, and no
    /// highlighted line of it is lost (two lines landing on one keep either's pixels).
    #[test]
    fn the_letterbox_highlight_is_squeezed_without_losing_lines()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = disccraft_project::Project::default();
        let id = project.add_menu(None)?;
        for _ in 0..3 {
            project.add_button(id, "Play".to_owned(), None, disccraft_project::Link::Stop)?;
        }
        project.menu_mut(id).ok_or("menu")?.widescreen = true;
        let menu = project.menu(id).ok_or("menu")?.clone();
        let rendered = disccraft_menu::render_menu(&project, &menu)?;
        let wide = disccraft_spu::decode_spu(&encode_menu_spu(&rendered)?)?;
        let boxed = disccraft_spu::decode_spu(&encode_letterbox_spu(&rendered)?)?;
        let layer = &rendered.highlight;
        assert_eq!(boxed.params.x, wide.params.x);
        assert_eq!(boxed.params.y, letterbox_line(layer.y, rendered.height));
        let last = layer.y + layer.height - 1;
        assert_eq!(
            boxed.bitmap.height,
            letterbox_line(last, rendered.height) - boxed.params.y + 1
        );
        // Every line of the highlight with a pixel on it has its pixels on its letterbox line.
        let width = usize::from(layer.width);
        for (row, line) in wide.bitmap.pixels.chunks_exact(width).enumerate() {
            let source = layer.y + u16::try_from(row)?;
            let at = usize::from(letterbox_line(source, rendered.height) - boxed.params.y);
            let target = boxed
                .bitmap
                .pixels
                .get(at * width..(at + 1) * width)
                .ok_or("row")?;
            for (x, &value) in line.iter().enumerate() {
                if value != 0 {
                    assert_ne!(target.get(x), Some(&0), "line {source} x {x}");
                }
            }
        }
        Ok(())
    }

    /// M6.1145: a loop is in whole seconds; the play ends with a video that ends within the last of them (its last
    /// picture stood still for the rest), and is as long as it is set otherwise. The length a menu gets is the video's,
    /// rounded up (M6.1401: at most 30 seconds).
    #[test]
    fn a_play_ends_with_its_video() -> Result<(), Box<dyn std::error::Error>> {
        use super::{background_seconds, loop_seconds};
        let dir = disccraft_test_support::TempDir::new("menu-play")?;
        let mut project = disccraft_project::Project::default();
        let menu = project.add_menu(None)?;
        let mut lengths = Vec::new();
        // 8 seconds, 8.5 seconds and 40 seconds, at 29.97 pictures a second.
        for pictures in [240_usize, 255, 1200] {
            let path = dir.join(format!("{pictures}.m2v"));
            std::fs::write(&path, pictures_of(pictures))?;
            let asset = project.add_asset(&path)?;
            let menu = project.menu(menu).ok_or("menu")?;
            let plays = [8, 9, 10, 30].map(|seconds| {
                let play = background_seconds(&project, menu, asset, seconds);
                (play * 100.0).round() / 100.0
            });
            lengths.push((loop_seconds(&project, asset), plays));
        }
        assert_eq!(
            lengths,
            [
                (Some(8), [8.0, 8.01, 10.0, 30.0]),
                (Some(9), [8.0, 8.51, 10.0, 30.0]),
                (Some(40), [8.0, 9.0, 10.0, 30.0]),
            ]
        );
        Ok(())
    }

    /// An NTSC MPEG-2 stream of so many I pictures of nothing.
    fn pictures_of(pictures: usize) -> Vec<u8> {
        let mut stream = Vec::new();
        for picture in 0..pictures {
            if picture % 15 == 0 {
                stream.extend([
                    0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24, 0x4E, 0x20, 0x23, 0x80,
                ]);
                stream.extend([0, 0, 1, 0xB5, 0x14, 0x82, 0x00, 0x01, 0x00, 0x00]);
                stream.extend([0, 0, 1, 0xB8, 0x00, 0x08, 0x00, 0x40]);
            }
            let order = u8::try_from(picture % 15).unwrap_or_default();
            stream.extend([0, 0, 1, 0x00, order >> 2, (order << 6) | 0x0F, 0xFF, 0xF8]);
            stream.extend([0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80]);
            stream.extend([0, 0, 1, 0x01, 0x22, 0x80, 0x80]);
        }
        stream
    }
}
