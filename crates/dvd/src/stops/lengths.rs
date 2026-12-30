//! M6.1368: what the build refused only once it had begun, with nothing of it in Project Check: a title that would last too
//! long, and clips with nothing left to play.

use super::{BuildStop, StopItem};
use crate::prepare;
use disccraft_project::{Project, Timeline};
use std::collections::BTreeSet;

/// The code of a title too long.
const TOO_LONG: &str = "titleTooLong";
/// The code of a clip with nothing to play.
pub(super) const EMPTY: &str = "emptyClip";

/// What makes the title of `timeline` last longer than the longest one there is: a gap between its clips, a picture on its
/// video track, or all of it with its sound, subtitles and chapters (one that has gone astray can ask for a hundred hours
/// of black). The first of them.
pub(super) fn too_long(project: &Project, timeline: &Timeline, stops: &mut Vec<BuildStop>) {
    let standard = project.settings.standard;
    let videos = timeline.videos();
    let of_a_clip = (0_usize..).zip(&videos).find_map(|(clip, video)| {
        let gap = prepare::Long::Gap.problem(timeline.video_gap(clip), standard);
        gap.or_else(|| {
            let frames = prepare::is_still(project, *video)
                .then(|| prepare::still_frames(timeline.video_trim(clip)))?;
            prepare::Long::Still.problem(frames, standard)
        })
    });
    let text = of_a_clip.or_else(|| {
        let end = if timeline.is_sound_only() {
            prepare::title_end_frame(project, timeline, 0)
        } else {
            prepare::black_after_video(project, timeline)?.1
        };
        prepare::Long::Title.problem(end, standard)
    });
    stops.extend(text.map(|text| BuildStop {
        code: TOO_LONG,
        item: StopItem::Timeline(timeline.id),
        text,
    }));
}

/// The most seconds a DVD's title plays: its time counts 90,000 a second in 32 bits (13 hours and a quarter).
const DVD_TITLE_SECONDS: f64 = 47_721.0;

/// The chapter playlists of a DVD's `timeline` (its `length` in frames) that last longer than a title can: each is a title of
/// its own, and a long chapter may be in it many times. (A Blu-ray's list has no such limit.)
pub(super) fn long_playlists(
    project: &Project,
    timeline: &Timeline,
    length: Option<i64>,
    stops: &mut Vec<BuildStop>,
) {
    if project.settings.kind != disccraft_project::DiscKind::Dvd {
        return;
    }
    let Some(length) = length else {
        return;
    };
    let end = project.settings.frame_rate().tick_of(length);
    let seconds = |chapter: u32| {
        let chapter = usize::try_from(chapter).ok()?;
        let start = timeline.chapters.get(chapter)?.time;
        let next = timeline.chapters.get(chapter.checked_add(1)?);
        let next = next.map_or(end, |next| next.time);
        Some((next.seconds() - start.seconds()).max(0.0))
    };
    let lists = project.chapter_playlists.values();
    for list in lists.filter(|list| list.timeline == timeline.id) {
        let long: f64 = list.chapters.iter().copied().filter_map(seconds).sum();
        if long > DVD_TITLE_SECONDS {
            stops.push(BuildStop {
                code: "playlistTooLong",
                item: StopItem::Timeline(timeline.id),
                text: format!(
                    "chapter playlist \"{}\" would last {:.0} hours (a title of a DVD has 13 at most)",
                    list.name,
                    (long / 3_600.0).floor()
                ),
            });
        }
    }
}

/// The clips of `timeline` with nothing left to play, where the build stops at one: a video clip that ends where it starts or
/// before (a DVD's, or an SD Blu-ray's MPEG-2) or starts past the end of its file, and all the sound of a timeline of sound
/// only. (An HD title shows a picture of such a video clip, and a title with video plays without such sound.) Gives the
/// video clips.
pub(super) fn nothing_left(
    project: &Project,
    timeline: &Timeline,
    stops: &mut Vec<BuildStop>,
) -> BTreeSet<usize> {
    let mut stop = |text: String| {
        stops.push(BuildStop {
            code: EMPTY,
            item: StopItem::Timeline(timeline.id),
            text,
        });
    };
    if timeline.is_sound_only() && prepare::plays_no_sound(project, timeline) {
        stop(
            "has only sound with nothing left to play: its start is at its end or after it"
                .to_owned(),
        );
    }
    let encoded = crate::encodes_title(project, timeline);
    let mut found = BTreeSet::new();
    for (clip, video) in timeline.videos().into_iter().enumerate() {
        let trim = timeline.video_trim(clip);
        if trim == disccraft_project::ClipTrim::default() || prepare::is_still(project, video) {
            continue;
        }
        let backwards = trim.end.is_some_and(|end| end <= trim.start);
        let past = || {
            trim.start > 0
                && (!encoded || trim.end.is_some())
                && prepare::video_frames(project, video)
                    .is_some_and(|frames| i64::from(trim.start) >= frames)
        };
        let text = match (backwards, encoded) {
            (true, false) => "its end is at its start or before it",
            (false, _) if past() => "it starts at the end of its file or after it",
            _ => continue,
        };
        let _ = found.insert(clip);
        stop(format!(
            "clip {} has nothing left to play: {text}",
            clip + 1
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    use crate::stops::tests::{codes, picture, video};
    use crate::stops::{BuildStop, build_stops, refusal};
    use disccraft_project::{
        AudioTrack, BdVideo, Chapter, ClipTrim, DiscKind, Project, SubtitleCue, SubtitleTrack,
        TimelineId,
    };
    use std::error::Error;

    /// A DVD, an SD Blu-ray and an HD one.
    const DISCS: [(DiscKind, bool); 3] = [
        (DiscKind::Dvd, false),
        (DiscKind::BluRay, false),
        (DiscKind::BluRay, true),
    ];

    /// `project` as `disc` of [`DISCS`].
    fn made(project: &Project, (kind, hd): (DiscKind, bool)) -> Project {
        let mut project = project.clone();
        project.settings.kind = kind;
        if hd {
            project.settings.bd_video = BdVideo::Hd720p59;
        }
        project
    }

    /// The frame of NTSC a second after `hours` hours.
    fn frames(hours: u32) -> u32 {
        (hours * 3_600 + 1) * 30_000 / 1_001
    }

    /// A second of 16-bit stereo silence, a WAV.
    fn silence() -> Vec<u8> {
        silence_of(48_000)
    }

    /// `samples` of 48 kHz 16-bit stereo silence, as a WAV file.
    fn silence_of(samples: u32) -> Vec<u8> {
        let bytes = samples * 4;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend_from_slice(
            b"WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xBB\0\0\0\xEE\x02\0\x04\0\x10\0data",
        );
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        wav
    }

    /// Gaps, pictures, and what goes on after the video, for more than ten hours: the build refused each with nothing said in
    /// Project Check. Nine hours are no matter.
    #[test]
    fn titles_of_more_than_ten_hours_are_found() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stops-long")?;
        let mut project = Project::default();
        for (name, bytes) in [("a.m2v", video(30)?), ("a.png", picture()?)] {
            std::fs::write(dir.path().join(name), bytes)?;
        }
        let film = project.add_asset(&dir.path().join("a.m2v"))?;
        let still = project.add_asset(&dir.path().join("a.png"))?;
        let id = project.add_timeline(film, Some("Film".to_owned()))?;
        type Change = fn(&mut Project, TimelineId, u32) -> Option<()>;
        let gap: Change = |project, id, long| {
            let found = project.timeline_mut(id)?;
            found.more_video = vec![found.video];
            found.video_gaps = vec![0, long];
            Some(())
        };
        let picture: Change = |project, id, long| {
            let still = *project.assets.keys().next_back()?;
            let found = project.timeline_mut(id)?;
            found.more_video = vec![still];
            let trim = ClipTrim {
                start: 0,
                end: Some(long),
            };
            found.video_trims = vec![ClipTrim::default(), trim];
            Some(())
        };
        let chapter: Change = |project, id, long| {
            let time = project.settings.frame_rate().tick_of(i64::from(long));
            let found = project.timeline_mut(id)?;
            found.chapters.push(Chapter {
                time,
                ..Chapter::default()
            });
            Some(())
        };
        let subtitle: Change = |project, id, long| {
            let rate = project.settings.frame_rate();
            let asset = project.add_asset(std::path::Path::new("text.srt")).ok()?;
            project.assets.get_mut(&asset)?.cues = Some(vec![SubtitleCue {
                start: rate.tick_of(0),
                end: rate.tick_of(i64::from(long)),
                text: "Hello".to_owned(),
                look: disccraft_project::CueLook::default(),
                image: None,
            }]);
            project.timeline_mut(id)?.subtitles = vec![SubtitleTrack {
                asset,
                stream: 0,
                language: "en".to_owned(),
                group: 0,
                spans: Vec::new(),
            }];
            Some(())
        };
        assert!(project.assets.contains_key(&still));
        for (change, said) in [
            (
                gap,
                "has a gap before a video clip that would last 12 hours",
            ),
            (
                picture,
                "has a picture on its video track that would last 12 hours",
            ),
            (
                chapter,
                "with its sound, subtitles and chapters would last 12 hours",
            ),
            (
                subtitle,
                "with its sound, subtitles and chapters would last 12 hours",
            ),
        ] {
            for disc in DISCS {
                let mut project = made(&project, disc);
                assert!(codes(&project).is_empty(), "{disc:?}");
                let short = project.clone();
                change(&mut project, id, frames(12)).ok_or("change")?;
                assert_eq!(codes(&project), ["titleTooLong"], "{disc:?} {said}");
                let refused = refusal(&project).unwrap_or_default();
                assert!(refused.contains(said), "{disc:?} {said}: {refused}");
                project = short;
                change(&mut project, id, frames(9)).ok_or("change")?;
                assert!(codes(&project).is_empty(), "{disc:?} {said}: 9 hours");
            }
        }
        Ok(())
    }

    /// M6.1368: with Reject Blu-ray Audio Truncation, a timeline of sound alone that does not end on a frame stops the
    /// build too, as one with video does (M6.1161). It was told of only by the build. (M6.1661: the sound of 0.55 s, as
    /// a second's 29.97 frames now have their 30th in the title, as Encore CS6 counts a sound's frames.)
    #[test]
    fn the_end_of_sound_alone_is_looked_at_too() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stops-sound-end")?;
        std::fs::write(dir.path().join("a.wav"), silence_of(26_400))?;
        let mut project = made(&Project::default(), (DiscKind::BluRay, true));
        project.settings.bd_reject_audio_tail = true;
        let sound = project.add_asset(&dir.path().join("a.wav"))?;
        let id = project.add_empty_timeline(None)?;
        let mut track = AudioTrack::of(sound);
        project.timeline_mut(id).ok_or("timeline")?.audio = vec![track.clone()];
        // (0.55 s is 16.48 frames.)
        assert_eq!(codes(&project), ["soundPastEnd"]);
        track.trim_end = Some(16);
        project.timeline_mut(id).ok_or("timeline")?.audio = vec![track];
        assert!(codes(&project).is_empty(), "{:?}", refusal(&project));
        Ok(())
    }

    /// M6.1368: a chapter of nine hours twice in a chapter playlist is a DVD title of 18, which its times do not count: the
    /// build refused it. Once is no matter, nor is a Blu-ray's.
    #[test]
    fn chapter_playlists_longer_than_a_dvd_title_are_found() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stops-long-list")?;
        std::fs::write(dir.path().join("a.m2v"), video(30)?)?;
        let mut project = Project::default();
        let film = project.add_asset(&dir.path().join("a.m2v"))?;
        let id = project.add_timeline(film, None)?;
        let rate = project.settings.frame_rate();
        project.timeline_mut(id).ok_or("timeline")?.chapters = [0, 15, i64::from(frames(9))]
            .map(|frame| Chapter {
                time: rate.tick_of(frame),
                ..Chapter::default()
            })
            .to_vec();
        let list = project.add_chapter_playlist(id, Some("Again".to_owned()))?;
        let set = |project: &mut Project, chapters: Vec<u32>| -> Option<()> {
            project.chapter_playlists.get_mut(&list)?.chapters = chapters;
            Some(())
        };
        set(&mut project, vec![0, 1, 2]).ok_or("list")?;
        assert!(codes(&project).is_empty());
        set(&mut project, vec![1, 0, 1]).ok_or("list")?;
        assert_eq!(codes(&project), ["playlistTooLong"]);
        let said = refusal(&project).unwrap_or_default();
        assert!(said.contains("\"Again\" would last 18 hours"), "{said}");
        project.settings.kind = DiscKind::BluRay;
        assert!(codes(&project).is_empty());
        Ok(())
    }

    /// Clips with nothing left of them, where the build stopped at them ("the source has no video in that range"): an HD title
    /// shows a picture of such a clip.
    #[test]
    fn clips_with_nothing_left_to_play_are_found() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("stops-empty")?;
        std::fs::write(dir.path().join("a.m2v"), video(30)?)?;
        std::fs::write(dir.path().join("a.wav"), silence())?;
        let mut project = Project::default();
        let film = project.add_asset(&dir.path().join("a.m2v"))?;
        let sound = project.add_asset(&dir.path().join("a.wav"))?;
        let id = project.add_timeline(film, Some("Film".to_owned()))?;
        let empty = project.add_empty_timeline(None)?;
        let found = |project: &Project| -> Vec<String> {
            let stops = build_stops(project).into_iter();
            let own = stops.filter(|stop: &BuildStop| stop.code == super::EMPTY);
            own.map(|stop| stop.text).collect()
        };
        let trim = |start, end| ClipTrim { start, end };
        let backwards = "clip 2 has nothing left to play: its end is at its start or before it";
        let past = "clip 2 has nothing left to play: it starts at the end of its file or after it";
        for (cut, sd, hd) in [
            (trim(0, None), None, None),
            (trim(15, Some(30)), None, None),
            (trim(15, Some(15)), Some(backwards), None),
            (trim(20, Some(3)), Some(backwards), None),
            (trim(0, Some(0)), Some(backwards), None),
            (trim(30, Some(45)), Some(past), Some(past)),
        ] {
            for disc in DISCS {
                let mut project = made(&project, disc);
                let timeline = project.timeline_mut(id).ok_or("timeline")?;
                timeline.more_video = vec![film];
                timeline.video_trims = vec![ClipTrim::default(), cut];
                let wanted: Vec<_> = if disc.1 { hd } else { sd }.into_iter().collect();
                assert_eq!(found(&project), wanted, "{disc:?} {cut:?}");
            }
        }
        // A timeline of sound alone, all of it cut away: every disc stops at it. Beside video it is no matter.
        for disc in DISCS {
            let mut project = made(&project, disc);
            let mut track = AudioTrack::of(sound);
            project.timeline_mut(empty).ok_or("empty")?.audio = vec![track.clone()];
            assert_eq!(found(&project), [""; 0], "{disc:?}");
            track.trim_start = 12;
            track.trim_end = Some(12);
            project.timeline_mut(id).ok_or("timeline")?.audio = vec![track.clone()];
            assert_eq!(found(&project), [""; 0], "{disc:?}");
            project.timeline_mut(empty).ok_or("empty")?.audio = vec![track];
            let said =
                "has only sound with nothing left to play: its start is at its end or after it";
            assert_eq!(found(&project), [said], "{disc:?}");
        }
        Ok(())
    }
}
