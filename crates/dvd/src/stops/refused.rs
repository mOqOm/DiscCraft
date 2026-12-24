//! M6.1368: the errors of the project's own check that a build stops at: what the disc cannot hold. It goes on with what
//! it can make (a link to an item that is gone goes nowhere, a button outside the frame cannot be seen), as Encore CS6 does
//! after Ignore and Continue. M6.1375: a DVD's too, which stopped at every error of the check.

use super::{BuildStop, left_off};
use disccraft_project::{AssetId, DiscKind, Problem, Project, Severity, Slide, Tick, Timeline};

/// The most buttons a Blu-ray's menu page is written with. (A DVD's has the first ones that it holds:
/// [`Project::buttons_on_disc`].)
const MOST_BUTTONS: usize = 255;

/// The errors of the check of `project` at which its build stops.
pub(super) fn of_the_check(project: &Project, stops: &mut Vec<BuildStop>) {
    let errors = project.check().into_iter();
    for problem in errors.filter(|problem| problem.severity == Severity::Error) {
        let Some(code) = refused(project, &problem) else {
            continue;
        };
        let (item, text) = left_off::subject(project, &problem.message);
        stops.push(BuildStop {
            code,
            item,
            text: text.to_owned(),
        });
    }
}

/// The code of `problem` when the build stops at it.
fn refused(project: &Project, problem: &Problem) -> Option<&'static str> {
    let dvd = project.settings.kind == DiscKind::Dvd;
    let about = |word: &str| -> Option<(u64, &str)> {
        let rest = problem.message.strip_prefix(word)?;
        let (id, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        Some((id.trim_end_matches(':').parse().ok()?, rest))
    };
    match problem.code.as_str() {
        "chapterOrder" => Some("chapterOrder"),
        "tooManyAudio" => Some("tooManyAudio"),
        "idMismatch" => problem
            .message
            .starts_with("timeline ")
            .then_some("idMismatch"),
        "tooManySubtitles" => Some("tooManySubtitles"),
        "firstChapter" => {
            let (id, _) = about("timeline ")?;
            let mut timelines = project.timelines.values();
            let timeline = timelines.find(|timeline| timeline.id.0 == id)?;
            starts_elsewhere(timeline).then_some("firstChapter")
        }
        "tooManyButtons" if !dvd => {
            let (id, _) = about("menu ")?;
            let mut menus = project.menus.values();
            let menu = menus.find(|menu| menu.id.0 == id)?;
            (menu.buttons.len() > MOST_BUTTONS).then_some("tooManyButtons")
        }
        "badSlideDuration" => {
            let (show, rest) = about("slideshow ")?;
            let slide = rest.strip_prefix("slide ")?.split(' ').next()?;
            let slide: usize = slide.parse().ok()?;
            let slide = project.slideshows.get(&show)?.slides.get(slide)?;
            is_no_frame(project, slide).then_some("badSlideDuration")
        }
        "subtitleCues" => {
            let (id, _) = about("subtitle asset ")?;
            shown_before_the_start(project, AssetId(id)).then_some("subtitleCues")
        }
        // A title has 99 chapters at most, and a DVD 99 titles.
        "tooManyChapters" if dvd => Some("tooManyChapters"),
        "tooManyEntries" if dvd => Some("tooManyEntries"),
        "tooManyTitles" if dvd => Some("tooManyTitles"),
        // What was asked for to keep a title from some viewers or players is not left out of a disc without a word.
        "badParentalLevel" => Some("badParentalLevel"),
        "badParentalChapter" => Some("badParentalChapter"),
        "badRegion" => Some("badRegion"),
        _ => None,
    }
}

/// Whether `timeline` has no chapter, or its first one is not at its start by the disc's clock (27 MHz).
fn starts_elsewhere(timeline: &Timeline) -> bool {
    let first = timeline.chapters.first();
    first.is_none_or(|first| crate::ticks_to_27m(first.time) != 0)
}

/// Whether `slide` is shown for no frame of the disc.
fn is_no_frame(project: &Project, slide: &Slide) -> bool {
    let rate = project.settings.frame_rate();
    slide.duration.0 <= 0 || rate.frame_at(rate.snap_nearest(slide.duration)) < 1
}

/// Whether the subtitles edited in the project for `asset` are on a timeline and one of them starts before it.
fn shown_before_the_start(project: &Project, asset: AssetId) -> bool {
    let cues = project
        .assets
        .get(&asset)
        .and_then(|asset| asset.cues.as_ref());
    let used = || {
        let mut tracks = project
            .timelines
            .values()
            .flat_map(|timeline| &timeline.subtitles);
        tracks.any(|track| track.asset == asset)
    };
    cues.is_some_and(|cues| cues.iter().any(|cue| cue.start < Tick::ZERO)) && used()
}

#[cfg(test)]
mod tests {
    use crate::stops::tests::{codes, picture, video};
    use crate::stops::{certain_stops, refusal};
    use disccraft_project::{
        AudioTrack, Chapter, DiscKind, Link, Project, SubtitleCue, SubtitleTrack, Tick,
    };
    use std::error::Error;

    /// One second.
    const SECOND: i64 = 254_016_000_000;

    type Change = fn(&mut Project) -> Option<()>;

    fn chapters(project: &mut Project, times: &[i64]) -> Option<()> {
        let id = *project.timelines.keys().next()?;
        project.timeline_mut(id)?.chapters = times
            .iter()
            .map(|time| Chapter {
                time: Tick(*time),
                ..Chapter::default()
            })
            .collect();
        Some(())
    }

    fn slide(project: &mut Project, long: i64) -> Option<()> {
        let show = project.slideshows.values_mut().next()?;
        show.slides.first_mut()?.duration = Tick(long);
        Some(())
    }

    fn entries(project: &mut Project, entries: &[u32]) -> Option<()> {
        let list = project.chapter_playlists.values_mut().next()?;
        list.chapters = entries.to_vec();
        Some(())
    }

    fn cues(project: &mut Project, cues: &[(i64, i64)]) -> Option<()> {
        let asset = project.assets.values_mut().next_back()?;
        let cue = |(start, end): &(i64, i64)| SubtitleCue {
            start: Tick(*start),
            end: Tick(*end),
            text: "Hello".to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        asset.cues = Some(cues.iter().map(cue).collect());
        Some(())
    }

    fn tracks(project: &mut Project, (sounds, subtitles): (usize, usize)) -> Option<()> {
        let subtitle = *project.assets.keys().next_back()?;
        let id = *project.timelines.keys().next()?;
        let timeline = project.timeline_mut(id)?;
        timeline.audio = vec![AudioTrack::empty(); sounds];
        let track = SubtitleTrack {
            asset: subtitle,
            stream: 0,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        };
        timeline.subtitles = vec![track; subtitles];
        Some(())
    }

    fn buttons(project: &mut Project, count: usize) -> Option<()> {
        let menu = project.menus.values_mut().next()?;
        let button = menu.buttons.first()?.clone();
        menu.buttons = vec![button; count];
        Some(())
    }

    /// A film of a second with a chapter playlist, a slideshow and a menu of one button, all of it led to.
    fn project(dir: &std::path::Path) -> Result<Project, Box<dyn Error>> {
        std::fs::write(dir.join("a.m2v"), video(30)?)?;
        std::fs::write(dir.join("a.png"), picture()?)?;
        std::fs::write(
            dir.join("a.srt"),
            "1\n00:00:00,100 --> 00:00:00,400\nHello\n",
        )?;
        let mut project = Project::default();
        let film = project.add_asset(&dir.join("a.m2v"))?;
        let still = project.add_asset(&dir.join("a.png"))?;
        let subtitle = project.add_asset(&dir.join("a.srt"))?;
        let film = project.add_timeline(film, Some("Film".to_owned()))?;
        let list = project.add_chapter_playlist(film, Some("Best".to_owned()))?;
        let show = project.add_slideshow(Some("Show".to_owned()))?;
        project.add_slide(show, still, Tick(SECOND))?;
        let menu = project.add_menu(Some("Main".to_owned()))?;
        let _ = project.add_button(menu, "Show".to_owned(), None, Link::Slideshow { id: show })?;
        chapters(&mut project, &[0, SECOND / 2]).ok_or("chapters")?;
        entries(&mut project, &[0]).ok_or("entries")?;
        let timeline = project.timeline_mut(film).ok_or("timeline")?;
        timeline.end_action = Link::Menu {
            id: menu,
            button: None,
        };
        project.settings.first_play = Link::ChapterPlaylist {
            id: list,
            entry: None,
        };
        let found = project.chapter_playlists.get_mut(&list).ok_or("list")?;
        found.end_action = Link::Timeline {
            id: film,
            chapter: 0,
        };
        assert!(project.assets.contains_key(&subtitle));
        Ok(project)
    }

    /// Each error of the project's check at which a build stopped in the middle stops it at its start, and the
    /// window offers no build that would fail. What such a build goes on with is left to it.
    #[test]
    fn what_a_disc_cannot_hold_stops_its_build_at_the_start() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stops-refused")?;
        let whole = project(dir.path())?;
        let stopped: [(&str, Change); 10] = [
            ("chapterOrder", |p| chapters(p, &[0, 9 * SECOND, SECOND])),
            ("chapterOrder", |p| {
                chapters(p, &[0, SECOND / 2, SECOND / 2])
            }),
            ("firstChapter", |p| chapters(p, &[SECOND / 10, SECOND / 2])),
            ("firstChapter", |p| chapters(p, &[-SECOND, SECOND / 2])),
            ("tooManyAudio", |p| tracks(p, (9, 0))),
            ("tooManySubtitles", |p| tracks(p, (0, 33))),
            ("subtitleCues", |p| {
                tracks(p, (0, 1))?;
                cues(p, &[(-SECOND, SECOND / 2)])
            }),
            ("badSlideDuration", |p| slide(p, 0)),
            ("badSlideDuration", |p| slide(p, SECOND / 1_000)),
            ("tooManyButtons", |p| buttons(p, 256)),
        ];
        let built: [Change; 10] = [
            |p| chapters(p, &[-5, SECOND / 2]),
            |p| tracks(p, (8, 32)),
            |p| {
                tracks(p, (0, 1))?;
                cues(p, &[(SECOND / 2, SECOND / 3), (0, SECOND / 9)])
            },
            // (No timeline shows them.)
            |p| cues(p, &[(-SECOND, SECOND / 2)]),
            |p| slide(p, SECOND * 2 / 5),
            |p| buttons(p, 255),
            |p| entries(p, &[]),
            // (M6.1392: a chapter that is not there.)
            |p| entries(p, &[0, 7]),
            |p| entries(p, &[7]),
            |p| {
                p.settings.title_remote = Link::Playlist { id: 999 };
                Some(())
            },
        ];
        let mut whole = whole;
        whole.settings.kind = DiscKind::BluRay;
        assert!(codes(&whole).is_empty(), "{:?}", refusal(&whole));
        for (code, change) in stopped {
            let mut project = whole.clone();
            change(&mut project).ok_or("change")?;
            assert_eq!(codes(&project), [code]);
            let certain = certain_stops(&project);
            assert!(certain.iter().any(|fault| fault.code == code), "{code}");
        }
        for (number, change) in built.into_iter().enumerate() {
            let mut project = whole.clone();
            change(&mut project).ok_or("change")?;
            let refused = refusal(&project);
            assert_eq!(refused, None, "{number}");
        }
        // M6.1375: a DVD stops at them too, but for the buttons past those of its menu page, and at more titles and chapters
        // than it has; a chapter playlist with more entries than a title has chapters is named in words.
        whole.settings.kind = DiscKind::Dvd;
        assert!(codes(&whole).is_empty(), "{:?}", refusal(&whole));
        for (code, change) in stopped {
            let mut project = whole.clone();
            change(&mut project).ok_or("change")?;
            let stops = codes(&project).contains(&code);
            assert_eq!(stops, code != "tooManyButtons", "{code}");
        }
        for (number, change) in built.into_iter().enumerate() {
            let mut project = whole.clone();
            change(&mut project).ok_or("change")?;
            assert_eq!(refusal(&project), None, "{number}");
        }
        let mut long = whole.clone();
        let times: Vec<i64> = (0..100).map(|index| index * SECOND).collect();
        chapters(&mut long, &times).ok_or("chapters")?;
        assert!(codes(&long).contains(&"tooManyChapters"));
        entries(&mut whole, &[0; 100]).ok_or("entries")?;
        let said = refusal(&whole).unwrap_or_default();
        assert!(said.contains("chapter playlist \"Best\" has "), "{said}");
        Ok(())
    }
}
