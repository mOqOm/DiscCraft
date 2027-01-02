//! DiscCraft whole-project checks (L2).
//!
//! This crate combines document validation with reachability, navigation,
//! capacity, and platform-support checks before a build starts.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::cognitive_complexity,
    clippy::indexing_slicing
)]

mod capacity;
mod menu_exits;
mod reach;
mod routing;
mod streams;

pub use disccraft_dvd::Estimate;
pub use disccraft_project::{Problem, Severity, has_errors};

use disccraft_dvd::StopItem;
use disccraft_project::{DiscKind, Project};

/// M6.1326: a Blu-ray asset's own GOP told against the format its titles are made in, which may be its file's (an SD
/// or an HD Blu-ray keeps video of an HD format in it, [`disccraft_dvd::asset_bd_video`]), where the project's own check
/// (which knows only the asset's own format and the disc's) told it against another. M6.1359: a DVD asset's against
/// film where the DVD makes it film ([`disccraft_dvd::asset_dvd_film`]: a film video with another preset too).
fn gops_in_the_made_format(project: &Project, problems: &mut Vec<Problem>) {
    for asset in project.assets.values() {
        let own = match project.settings.kind {
            DiscKind::BluRay => asset.bluray_gop_n.is_some(),
            DiscKind::Dvd => asset.transcode_gop_n.is_some() && asset.transcode_kbps.is_some(),
        };
        if !own {
            continue;
        }
        let told = project.shortened_gop(
            asset,
            (
                project.asset_bd_video(asset.id),
                project.asset_bd_mpeg2(asset.id),
                asset.transcode_film,
            ),
        );
        let made = project.shortened_gop(
            asset,
            (
                disccraft_dvd::asset_bd_video(project, asset.id),
                disccraft_dvd::asset_bd_mpeg2(project, asset.id),
                project.settings.kind == DiscKind::Dvd
                    && disccraft_dvd::asset_dvd_film(project, asset.id),
            ),
        );
        if told == made {
            continue;
        }
        if let Some(told) = told {
            problems.retain(|problem| *problem != told);
        }
        problems.extend(made);
    }
}

/// Checks the whole project before building.
pub fn check_project(project: &Project) -> Vec<Problem> {
    // Its questions are all of the files as they are now.
    let _look = disccraft_dvd::OneLook::new();
    // Transcoded files located for the disc's kind are what the build takes (a source that is gone with them is
    // fine, as in Encore after Locate Transcoded File).
    let located;
    let project = if project.has_located_transcodes() {
        located = project
            .with_located_transcodes()
            .unwrap_or_else(|_| project.clone());
        &located
    } else {
        project
    };
    // (M6.1243: and what each file's clips make of it is found once, not for each clip.)
    let _same = disccraft_dvd::ProjectLook::new(project);
    let mut problems = project.check();
    gops_in_the_made_format(project, &mut problems);
    // M6.1143: what nothing leads to and would stop the build is left off the disc; what is wrong with it is told all the
    // same, but stops nothing.
    let left = disccraft_dvd::left_off(project);
    let trimmed = (!left.is_empty()).then(|| disccraft_dvd::without(project, &left));
    let disc = trimmed.as_ref().unwrap_or(project);
    let _same_disc = trimmed.as_ref().map(disccraft_dvd::ProjectLook::new);
    if trimmed.is_some() {
        let stay = disc.check();
        for problem in &mut problems {
            if problem.severity == Severity::Error && !stay.contains(problem) {
                problem.severity = Severity::Warning;
            }
        }
    }
    let errors = problems.iter();
    let errors = errors.filter(|problem| problem.severity == Severity::Error);
    let errors: Vec<String> = errors.map(|problem| problem.code.clone()).collect();

    reach::check(project, &mut problems);
    say_left_off(&left, &mut problems);
    // What would stop the build at its files, clips and chapters (M6.867): an error, also where the project's own check
    // only warns of it (a file that is offline).
    let stops = disccraft_dvd::build_stops(project);
    let of_the_disc = trimmed.as_ref().map(disccraft_dvd::build_stops);
    let undecodable = trimmed.as_ref().map(disccraft_dvd::undecodable_videos);
    let stopped = |asset| stops.iter().any(|stop| stop.item == StopItem::Asset(asset));
    // A video the build would have to convert but whose picture does not decode: the build would stop at it.
    problems.extend(
        disccraft_dvd::undecodable_videos(project)
            .into_iter()
            .filter(|(asset, _)| !stopped(*asset))
            .map(|(asset, name)| {
                let on_the_disc = undecodable
                    .as_ref()
                    .is_none_or(|found| found.iter().any(|(id, _)| *id == asset));
                let told = if on_the_disc { error } else { warning };
                told(
                    "undecodableVideo",
                    disccraft_dvd::undecodable_message(asset, &name),
                )
            }),
    );

    // (M6.1375: an error that the disc is made with all the same leaves the rest to be looked at.)
    let on_the_disc = of_the_disc.as_ref().unwrap_or(&stops);
    let stops_there =
        |code: &String| code == "missingAsset" || on_the_disc.iter().any(|stop| stop.code == code);
    if !errors.iter().any(stops_there) {
        let built = disc.with_faults_as_built();
        // (A DVD's commands; a Blu-ray has no limit on its titles.)
        if project.settings.kind == DiscKind::Dvd {
            check_navigation(&built, &mut problems);
        }
        // M6.698: buttons the arrow keys never reach.
        routing::check(disc, &mut problems);
        // M6.1633: the size and the rates as the build counts them: with the button transitions and a Blu-ray's videos
        // that play in place of parental chapters as hidden titles, as the estimate has them ([`usage`]). They were left
        // out: of a 10-second DVD title behind a button with a 6-second transition, the check let a disc of 2.6 MB go whose
        // build stopped at once as too long for it, and told a rate of 2.3 Mbit/s where the estimate said 1.4.
        let counted = built
            .with_transitions_expanded()
            .and_then(disccraft_dvd::with_parental_titles);
        let counted = counted.as_ref().unwrap_or(&*built);
        // (M6.1722: what each file's clips make of it found once for that project too: an HD Blu-ray's rates looked for the
        // asset of each file of its clips through all the assets, two thirds of the 0.9 to 1.1 seconds the check of an HD
        // Blu-ray of 1,000 videos took, where 0.1.0-alpha.31's took 0.1 to 0.3.)
        let _same_counted = disccraft_dvd::ProjectLook::new(counted);
        capacity::check(counted, &mut problems);
        streams::check(disc, &mut problems);
        // The estimate failed at what is said above.
        let of_the_same = |code: &str| {
            [
                "assetOffline",
                "unreadableFile",
                "undecodedSound",
                "emptyClip",
                "titleTooLong",
            ]
            .contains(&code)
        };
        if on_the_disc.iter().any(|stop| of_the_same(stop.code)) {
            problems.retain(|problem| problem.code != "unsupportedMedia");
        }
    }
    // M6.962: a title that plays without sound its video has.
    for (timeline, kinds) in disccraft_dvd::sound_left_out(project) {
        problems.push(warning(
            "soundLeftOut",
            format!(
                "timeline {} plays without the {} sound of its video, which DiscCraft cannot decode",
                timeline.0,
                kinds.join(" / ")
            ),
        ));
    }
    // (M6.1769 warned of Dolby Digital at 44.1 kHz on the way, which was not decoded right; M6.1776 converts it right.)
    // M6.1780: Dolby Digital that is damaged where a title plays it, silent there on the disc.
    problems.extend(damaged_sound(project));
    // M6.1401: a moving menu that the disc has no room for all of.
    for (menu, there, whole) in disccraft_dvd::menus_cut(disc) {
        problems.push(warning(
            "menuDurationCut",
            format!(
                "menu {} plays {there} of its {whole} seconds: the disc has no room for more of its menus",
                menu.0
            ),
        ));
    }
    // M6.1117: chapters nearer to each other than Encore has any.
    for (timeline, chapter, apart) in disccraft_dvd::close_chapters(project) {
        problems.push(warning(
            "chaptersClose",
            format!(
                "timeline {} chapters {} and {chapter} are less than half a second apart (frames: {apart})",
                timeline.0,
                chapter - 1
            ),
        ));
    }
    // (And those of them that take the GOP beside theirs in video that goes on the disc as it is.)
    let moved = disccraft_dvd::chapters_moved(project).into_iter();
    problems.extend(moved.map(|moved| warning(moved.code, moved.message())));
    for stop in &stops {
        let message = stop.message();
        let known = problems
            .iter_mut()
            .find(|problem| problem.code == stop.code && problem.message == message);
        let on_the_disc = of_the_disc.as_ref().is_none_or(|all| all.contains(stop));
        match known {
            Some(problem) if on_the_disc => problem.severity = Severity::Error,
            Some(_) => {}
            None if on_the_disc => problems.push(error(stop.code, message)),
            None => problems.push(warning(stop.code, message)),
        }
    }

    problems
}

/// M6.1780: the warnings `dolbyDigitalDamaged` of the Dolby Digital that titles of `project` play where it is damaged
/// ([`disccraft_dvd::damaged_sound`]): the disc is silent there (a build says them too).
#[must_use]
pub fn damaged_sound(project: &Project) -> Vec<Problem> {
    let frames = project.settings.frame_rate();
    let time = |seconds: f64| {
        let frame = (seconds.max(0.0) * frames.as_f64()).round();
        disccraft_project::format_time(frames.tick_of(frame as i64), &project.settings)
    };
    let said = disccraft_dvd::damaged_sound(project).into_iter().map(|(asset, damaged)| {
        let (start, seconds) = (time(damaged.first), damaged.seconds);
        let message = match damaged.places {
            1 => format!(
                "asset {} has damaged Dolby Digital at {start} of the file ({seconds:.2} seconds): the disc is silent \
                 there. If that sound matters, use another recording or file of it that is not damaged there",
                asset.0
            ),
            places => format!(
                "asset {} has damaged Dolby Digital in {places} places from {start} of the file ({seconds:.2} seconds \
                 in all): the disc is silent there. If that sound matters, use another recording or file of it that is \
                 not damaged there",
                asset.0
            ),
        };
        warning("dolbyDigitalDamaged", message)
    });
    said.collect()
}

/// Says which items are left off the disc, in place of that nothing leads to them.
fn say_left_off(left: &[disccraft_dvd::LeftOff], problems: &mut Vec<Problem>) {
    for left in left {
        let item = match left.item {
            StopItem::Timeline(id) => format!("timeline {}", id.0),
            StopItem::Slideshow(id) => format!("slideshow {id}"),
            StopItem::Menu(id) => format!("menu {}", id.0),
            StopItem::Disc | StopItem::Asset(_) => continue,
        };
        let orphan = format!("{item} is unreachable");
        problems.retain(|problem| problem.message != orphan);
        problems.push(warning(
            "leftOff",
            format!(
                "{item} is left off the disc: nothing leads to it, and it would stop the build"
            ),
        ));
    }
}

/// Returns the estimated disc usage for a project (M6.1143: without what the build leaves off).
pub fn usage(project: &Project) -> Result<Estimate, String> {
    // M6.1633: and a Blu-ray's videos that play in place of parental chapters, as the build counts them.
    let expanded = disccraft_dvd::counted_on_the_disc(project)
        .map(|(expanded, _)| expanded)
        .map_err(|err| err.to_string())?;
    disccraft_dvd::estimate(&expanded).map_err(|err| err.to_string())
}

/// Appends a navigation problem if compilation fails.
fn check_navigation(project: &Project, problems: &mut Vec<Problem>) {
    if let Err(err) = disccraft_nav::compile(project) {
        problems.push(error("navigation", err.to_string()));
    }
}

/// Builds an error problem.
pub(crate) fn error(code: &str, message: String) -> Problem {
    Problem {
        severity: Severity::Error,
        code: code.to_string(),
        message,
    }
}

/// Builds a warning problem.
pub(crate) fn warning(code: &str, message: String) -> Problem {
    Problem {
        severity: Severity::Warning,
        code: code.to_string(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::{check_project, usage};
    use disccraft_project::{
        DiscKind, Link, MenuBackground, Problem, Project, Severity, Tick, VideoStandard,
    };
    use std::error::Error;
    use std::path::Path;

    fn has_warning_code(problems: &[Problem], code: &str) -> bool {
        problems
            .iter()
            .any(|problem| problem.code == code && problem.severity == Severity::Warning)
    }

    #[test]
    fn bluray_project_with_menu_has_no_bluray_warning() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        project.add_menu(None)?;

        let problems = check_project(&project);
        assert!(!has_warning_code(&problems, "blurayMenusIgnored"));
        assert!(!has_warning_code(&problems, "blurayNotSupported"));
        Ok(())
    }

    /// M6.1401: a moving menu that a DVD has no room for all of is told, with how much of it there is; one that fits at a
    /// lower rate is not, nor is any on a Blu-ray.
    #[test]
    fn a_menu_too_long_for_the_disc_is_told() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("loop.mp4"))?;
        let menu = project.add_menu(None)?;
        let mut cut = |kind: DiscKind, length: u32| -> Result<Vec<String>, Box<dyn Error>> {
            project.settings.kind = kind;
            project.menu_mut(menu).ok_or("menu")?.background = MenuBackground::Video {
                asset,
                seconds: length,
                layers: None,
            };
            let problems = check_project(&project).into_iter();
            Ok(problems
                .filter(|problem| problem.code == "menuDurationCut")
                .map(|problem| problem.message)
                .collect())
        };
        assert!(cut(DiscKind::Dvd, 3_600)?.is_empty());
        assert_eq!(
            cut(DiscKind::Dvd, 7_200)?,
            ["menu 2 plays 4060 of its 7200 seconds: the disc has no room for more of its menus"]
        );
        assert!(cut(DiscKind::BluRay, 7_200)?.is_empty());
        Ok(())
    }

    /// M6.579: an empty timeline (no video yet) adds nothing to the estimate instead of failing it (Encore CS6 counts
    /// 2 KB of it). M6.1358: the check says nothing of it, as Encore's, and the build makes it.
    #[test]
    fn an_empty_timeline_is_left_out_of_the_estimate() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let _ = project.add_empty_timeline(None)?;
        let estimate = usage(&project)?;
        assert!(estimate.timelines.is_empty());
        assert!(
            check_project(&project)
                .iter()
                .all(|problem| problem.severity != Severity::Error),
            "{:?}",
            check_project(&project)
        );
        Ok(())
    }

    /// M6.867: what the model only warns about, as a project on its way has it, is an error here when the build stops at
    /// it; and what stops a DVD alone is not said of a Blu-ray (its hundredth title). M6.1375: a slideshow without slides
    /// and a menu without buttons stop none.
    #[test]
    fn what_stops_the_build_is_an_error() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let _ = project.add_slideshow(None)?;
        let _ = project.add_menu(None)?;
        let gone = project.add_asset(Path::new("not-there.m2v"))?;
        let film = project.add_timeline(gone, None)?;
        project.settings.first_play = Link::Timeline {
            id: film,
            chapter: 0,
        };
        let errors = |project: &Project| -> Vec<String> {
            check_project(project)
                .into_iter()
                .filter(|problem| problem.severity == Severity::Error)
                .map(|problem| problem.code)
                .collect()
        };
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            project.settings.kind = kind;
            let errors = errors(&project);
            assert_eq!(errors, ["assetOffline"], "{kind:?}");
            for code in ["emptySlideshow", "menuWithoutButtons"] {
                assert!(
                    has_warning_code(&check_project(&project), code),
                    "{kind:?} {code}"
                );
            }
        }

        for _ in 0..99 {
            let _ = project.add_timeline(gone, None)?;
        }
        assert!(!errors(&project).iter().any(|code| code == "tooManyTitles"));
        project.settings.kind = DiscKind::Dvd;
        assert!(errors(&project).iter().any(|code| code == "tooManyTitles"));
        Ok(())
    }

    /// M6.1143: an item nothing leads to that would stop the build is left off the disc: a warning that names it, for the
    /// errors there were; led to, it stops the build as before.
    #[test]
    fn what_is_left_off_the_disc_is_only_warned_about() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("check-left-off")?;
        let video = dir.join("film.m2v");
        let frame = disccraft_mpeg2venc::rgb_to_frame420(720, 480, &vec![128; 720 * 480 * 3])?;
        let options = disccraft_mpeg2venc::StillOptions {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            max_bytes: 200_000,
            wide: false,
        };
        std::fs::write(&video, disccraft_mpeg2venc::encode_still(&frame, &options)?)?;
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = Project::default();
            project.settings.kind = kind;
            let film = project.add_asset(&video)?;
            let film = project.add_timeline(film, None)?;
            project.settings.first_play = Link::Timeline {
                id: film,
                chapter: 0,
            };
            // (The first menu is where the Title button goes when it is set to none.)
            let main = project.add_menu(None)?;
            let play = project.settings.first_play.clone();
            let _ = project.add_button(main, "Play".to_owned(), None, play)?;
            let gone = project.add_asset(&dir.join("gone.png"))?;
            let show = project.add_slideshow(None)?;
            project.add_slide(show, gone, Tick(254_016_000_000))?;
            let bare = project.add_menu(None)?;
            let background = MenuBackground::image(gone);
            project.menu_mut(bare).ok_or("menu")?.background = background;
            let of = |project: &Project, severity: Severity| -> Vec<Problem> {
                let all = check_project(project).into_iter();
                all.filter(|problem| problem.severity == severity).collect()
            };
            let errors = of(&project, Severity::Error);
            assert!(errors.is_empty(), "{kind:?} {errors:?}");
            let warnings = of(&project, Severity::Warning);
            let left: Vec<&str> = warnings
                .iter()
                .filter(|problem| problem.code == "leftOff")
                .map(|problem| problem.message.as_str())
                .collect();
            let why = "is left off the disc: nothing leads to it, and it would stop the build";
            let expected = [
                format!("slideshow {show} {why}"),
                format!("menu {} {why}", bare.0),
            ];
            assert_eq!(left, expected, "{kind:?}");
            let orphan = format!("menu {} is unreachable", bare.0);
            assert!(!warnings.iter().any(|problem| problem.message == orphan));

            let end = Link::Menu {
                id: bare,
                button: None,
            };
            project.timeline_mut(film).ok_or("film")?.end_action = end;
            let errors = of(&project, Severity::Error);
            assert!(
                errors.iter().any(|problem| problem.code == "assetOffline"),
                "{kind:?} {errors:?}"
            );
        }
        Ok(())
    }

    /// M6.1117: chapters nearer to each other than Encore has any on a DVD (15 frames on an NTSC one, 12 on a PAL one) are
    /// pointed out, not of a Blu-ray.
    #[test]
    fn chapters_close_to_each_other_are_pointed_out() -> Result<(), Box<dyn Error>> {
        for (standard, least) in [(VideoStandard::Ntsc, 15), (VideoStandard::Pal, 12)] {
            let mut project = Project::default();
            project.settings.standard = standard;
            let rate = project.settings.frame_rate();
            let asset = project.add_asset(Path::new("movie.mp4"))?;
            let timeline = project.add_timeline(asset, None)?;
            // Each as far behind the one before: just enough, a frame less, and a frame.
            let mut frame = 0;
            for apart in [least, least - 1, least, 1] {
                frame += apart;
                project.add_chapter(timeline, rate.tick_of(frame), None)?;
            }
            let said = |project: &Project| -> Vec<String> {
                let close = check_project(project).into_iter();
                let close = close.filter(|problem| problem.code == "chaptersClose");
                close.map(|problem| problem.message).collect()
            };
            // (A file's own chapters can be within one frame.)
            let last = Tick(rate.tick_of(frame).0 + 1_000);
            project.add_chapter(timeline, last, None)?;
            let name = format!("timeline {} chapters", timeline.0);
            let near = "are less than half a second apart";
            let expected = [
                format!("{name} 2 and 3 {near} (frames: {})", least - 1),
                format!("{name} 4 and 5 {near} (frames: 1)"),
                format!("{name} 5 and 6 {near} (frames: 0)"),
            ];
            assert_eq!(said(&project), expected, "{standard:?}");
            let problems = check_project(&project);
            assert!(has_warning_code(&problems, "chaptersClose"));
            project.settings.kind = DiscKind::BluRay;
            assert!(said(&project).is_empty(), "{standard:?}");
        }
        Ok(())
    }

    /// M6.1246: a DVD as a random-disc test made it (an NTSC film converted at 4 Mbit/s CBR, trimmed, after black, with two
    /// audio tracks of one 5.1 WAV kept as PCM) is refused by the build's bit rate budget: the check says so as an error
    /// of the timeline, with each track's rate and the limit, where it said only that the disc's size could not be
    /// estimated ("too many audio tracks for the DVD mux rate"); and the build refuses it at its start in the same words.
    /// With one of the tracks, nothing is said of the sound.
    /// M6.1359 (docs/encore-behavior.md 9.96): an NTSC DVD makes a film video film with a preset of 29.97 frames too
    /// (Encore's NTSC DV High quality 7Mb VBR 2 Pass, N Frames 15), its GOPs at most 14 pictures (36 fields): the whole
    /// check tells its GOP is made shorter, as with a film preset; the project alone knows only the preset.
    #[test]
    fn a_film_video_s_own_gop_is_told_against_film_with_any_preset() -> Result<(), Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let dir = disccraft_test_support::TempDir::new("check-film-gop")?;
        let made = |name: &str, pulldown: bool| -> Result<std::path::PathBuf, Box<dyn Error>> {
            let path = dir.join(name);
            let mut encoder = Encoder::new(EncoderConfig {
                standard: disccraft_mpeg2venc::Standard::Ntsc,
                gop_size: 12,
                bitrate: 2_000_000,
                max_bitrate: 8_000_000,
                wide: false,
                format: Format::Sd,
                pulldown,
            })?;
            let grey = disccraft_mpeg2venc::Frame420 {
                width: 720,
                height: 480,
                y: vec![120; 720 * 480],
                cb: vec![128; 360 * 240],
                cr: vec![128; 360 * 240],
            };
            let mut stream = Vec::new();
            for _ in 0..48 {
                stream.extend(encoder.encode_frame(&grey)?);
            }
            stream.extend(encoder.finish());
            std::fs::write(&path, stream)?;
            Ok(path)
        };
        let told = |path: &Path| -> Result<(Vec<String>, Vec<String>), Box<dyn Error>> {
            let mut project = Project::default();
            project.settings.kind = DiscKind::Dvd;
            project.settings.standard = VideoStandard::Ntsc;
            let movie = project.add_asset(path)?;
            let asset = project.assets.get_mut(&movie).ok_or("movie")?;
            asset.transcode_kbps = Some(7_000);
            asset.transcode_film = false;
            asset.transcode_gop_n = Some(15);
            let title = project.add_timeline(movie, None)?;
            project.settings.first_play = Link::Timeline {
                id: title,
                chapter: 0,
            };
            let shortened = |problems: Vec<Problem>| -> Vec<String> {
                problems
                    .into_iter()
                    .filter(|problem| problem.code == "gopShortened")
                    .map(|problem| problem.message)
                    .collect()
            };
            Ok((
                shortened(project.check()),
                shortened(check_project(&project)),
            ))
        };
        let film = made("film.m2v", true)?;
        let (alone, whole) = told(&film)?;
        assert!(alone.is_empty(), "{alone:?}");
        assert_eq!(
            whole,
            vec![
                "asset 1 has its own GOP of 15 frames, more than the 14 a DVD allows, and is made 14 frames long"
                    .to_owned()
            ]
        );
        // Video of 29.97 frames takes 15.
        let video = made("video.m2v", false)?;
        assert_eq!(told(&video)?, (Vec::new(), Vec::new()));
        Ok(())
    }

    #[test]
    fn sound_that_leaves_converted_video_too_little_is_told() -> Result<(), Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        use disccraft_project::{AudioTrack, ClipTrim, TranscodeMode};
        let dir = disccraft_test_support::TempDir::new("check-too-much-sound")?;
        // 200 grey pictures, a DVD's own MPEG-2 (converted only as its asset asks).
        let video = dir.join("movie.m2v");
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 2_000_000,
            max_bitrate: 8_000_000,
            wide: true,
            format: Format::Sd,
            pulldown: false,
        })?;
        let grey = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![120; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        let mut stream = Vec::new();
        for _ in 0..200 {
            stream.extend(encoder.encode_frame(&grey)?);
        }
        stream.extend(encoder.finish());
        std::fs::write(&video, stream)?;
        // A second of 5.1 silence, 16 bits at 48 kHz.
        let sound = dir.join("five-one.wav");
        let bytes = 48_000_u32 * 12;
        let mut wav = [
            b"RIFF",
            &[0xFF; 4][..],
            b"WAVEfmt ",
            &[16, 0, 0, 0, 1, 0, 6, 0],
        ]
        .concat();
        wav.extend([48_000, bytes].map(u32::to_le_bytes).as_flattened());
        wav.extend([12_u16, 16].map(u16::to_le_bytes).as_flattened());
        wav.extend([b"data", &bytes.to_le_bytes()[..]].concat());
        wav.resize(wav.len() + bytes as usize, 0);
        std::fs::write(&sound, wav)?;

        let mut project = Project::default();
        project.settings.kind = DiscKind::Dvd;
        project.settings.standard = VideoStandard::Ntsc;
        project.settings.widescreen = true;
        let movie = project.add_asset(&video)?;
        let asset = project.assets.get_mut(&movie).ok_or("movie")?;
        asset.transcode_kbps = Some(4_000);
        asset.transcode_mode = TranscodeMode::Cbr;
        asset.transcode_film = true;
        let pcm = project.add_asset(&sound)?;
        let title = project.add_timeline(movie, None)?;
        project.settings.first_play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        let timeline = project.timeline_mut(title).ok_or("timeline")?;
        timeline.name = "nosound".to_owned();
        timeline.video_gaps = vec![163];
        timeline.video_trims = vec![ClipTrim {
            start: 153,
            end: None,
        }];
        timeline.audio = vec![AudioTrack::of(pcm), AudioTrack::of(pcm)];
        let problems = check_project(&project);
        let told: Vec<&Problem> = problems
            .iter()
            .filter(|problem| problem.code == "tooMuchSound")
            .collect();
        let text = "has sound of 9216000 bits per second (audio track 1: 4608000, audio track 2: 4608000), and a DVD \
                    has room for less than 7680000 beside video that is converted: use Dolby Digital in place of PCM, \
                    or fewer audio tracks, or PCM of fewer channels";
        let message = format!("timeline {} {text}", title.0);
        let found = told
            .first()
            .map(|problem| (&problem.message, problem.severity));
        assert_eq!(told.len(), 1, "{problems:?}");
        assert_eq!(found, Some((&message, Severity::Error)));
        // (Not as well that the size cannot be estimated, nor that the sound leaves the video little.)
        assert!(
            !problems
                .iter()
                .any(|problem| problem.code == "unsupportedMedia"
                    || problem.message.contains("whose packs leave")),
            "{problems:?}"
        );
        let refused = disccraft_dvd::refusal(&project).unwrap_or_default();
        assert!(
            refused.contains(&format!("\"nosound\" {text}")),
            "{refused}"
        );

        project.timeline_mut(title).ok_or("timeline")?.audio.pop();
        let problems = check_project(&project);
        assert!(
            !problems.iter().any(|problem| problem.code == "tooMuchSound"
                || problem.code == "unsupportedMedia"),
            "{problems:?}"
        );
        assert_eq!(disccraft_dvd::refusal(&project), None);
        Ok(())
    }

    #[test]
    fn usage_reports_missing_asset() -> Result<(), Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "disccraft-check-lib-missing-{}.m2v",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut project = Project::default();
        let asset = project.add_asset(&path)?;
        let _timeline = project.add_timeline(asset, None)?;

        assert!(usage(&project).is_err());
        Ok(())
    }

    /// M6.1780: an empty AC-3 file (0 bytes) stops the build ("no frame of sound in it"), and the check says so before it, as
    /// an error: as a timeline of its own (Import as Timeline: sound over black) and on an audio track of a video, on an NTSC
    /// DVD and Blu-ray (the forms M6.1791 built).
    #[test]
    fn an_empty_ac3_file_is_an_error_before_the_build() -> Result<(), Box<dyn Error>> {
        use disccraft_project::AudioTrack;
        let dir = disccraft_test_support::TempDir::new("check-empty-ac3")?;
        let empty = dir.join("empty.ac3");
        std::fs::write(&empty, [])?;
        let video = dir.join("pictures.m2v");
        disccraft_test_support::made::video(&video)?;
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            for on_a_video in [false, true] {
                let case = format!("{kind:?} on a video: {on_a_video}");
                let mut project = Project::default();
                project.settings.kind = kind;
                project.settings.standard = VideoStandard::Ntsc;
                let timeline = if on_a_video {
                    let pictures = project.add_asset(&video)?;
                    project.add_timeline(pictures, None)?
                } else {
                    project.add_empty_timeline(None)?
                };
                let sound = project.add_asset(&empty)?;
                project
                    .timeline_mut(timeline)
                    .ok_or("timeline")?
                    .audio
                    .push(AudioTrack::of(sound));
                project.settings.first_play = Link::Timeline {
                    id: timeline,
                    chapter: 0,
                };
                let message = format!("asset {} cannot be read: no frame of sound in it", sound.0);
                let errors: Vec<(String, String)> = check_project(&project)
                    .into_iter()
                    .filter(|problem| problem.severity == Severity::Error)
                    .map(|problem| (problem.code, problem.message))
                    .collect();
                assert_eq!(
                    errors,
                    [("unreadableFile".to_owned(), message.clone())],
                    "{case}"
                );
                // (What the build stops at.)
                let stops = disccraft_dvd::build_stops(&project);
                let stops: Vec<(&str, String)> = stops
                    .iter()
                    .map(|stop| (stop.code, stop.message()))
                    .collect();
                assert_eq!(stops, [("unreadableFile", message)], "{case}");
            }
        }
        Ok(())
    }

    /// M6.1722: the check of an HD Blu-ray of many videos finds the assets of each of their files once, also for the project
    /// whose size and rates it counts (with its hidden titles): its rates looked for the asset of each file of its clips
    /// through all the assets (two thirds of the 0.9 to 1.1 seconds the check of 1,000 videos took).
    #[test]
    fn the_check_of_many_hd_videos_goes_through_the_assets_a_few_times()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("check-asset-walks")?;
        let first = dir.join("v0.m2v");
        disccraft_test_support::made::video(&first)?;
        let walks = |videos: usize| -> Result<u64, Box<dyn Error>> {
            let mut project = Project::default();
            project.settings.kind = DiscKind::BluRay;
            project.settings.bd_video = disccraft_project::BdVideo::Hd720p23;
            for at in 0..videos {
                let path = dir.join(format!("v{at}.m2v"));
                if !path.is_file() {
                    std::fs::copy(&first, &path)?;
                }
                let asset = project.add_asset(&path)?;
                let _ = project.add_timeline(asset, Some(format!("T{at}")))?;
            }
            let before = disccraft_dvd::asset_walks();
            let _ = check_project(&project);
            Ok(disccraft_dvd::asset_walks() - before)
        };
        let (few, many) = (walks(3)?, walks(30)?);
        assert!(
            many <= few,
            "{few} walks through the assets for 3 videos, {many} for 30"
        );
        Ok(())
    }
}
