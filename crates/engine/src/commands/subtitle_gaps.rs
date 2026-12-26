//! M6.1354: Encore's Fix Gaps on a subtitle track (the right-click of a subtitle clip, of a subtitle track's header and of
//! the track where it has no clip). A Blu-ray title whose frame is not 720x480 needs five frames between two subtitles
//! ([`disccraft_dvd::streams::MIN_SUBTITLE_GAP_FRAMES`]: Encore's help, "Automatically fix subtitle frame gaps for Blu-ray
//! discs"). As Encore CS6 does (docs/encore-behavior.md 9.95), each gap of the track that is less is widened by the
//! frames it lacks: the earlier clip ends half of them sooner (rounded down) and the later one starts the rest later,
//! each only when it is still 12 frames or longer after it; a clip that would be shorter stays, and the gap stays less.

use crate::params::{req_u64, req_usize};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_dvd::streams::{MIN_SUBTITLE_GAP_FRAMES, subtitle_gap_rate};
use disccraft_menu::subtitle_file::track_cues;
use disccraft_project::{Tick, TimelineId};
use serde_json::{Value, json};

use super::always_enabled;
use super::subtitle::{editable_cues, own_subtitles, track_param};
use super::subtitle_pictures::refuse_pictures;

/// Ticks per second (`filmcraft-time`).
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// The shortest a clip is left by Fix Gaps, in frames (Encore CS6: "Those clips are of minimum allowed duration").
const SHORTEST_FIXED_FRAMES: i64 = 12;

/// Subtitle gap commands.
pub(crate) const COMMANDS: &[CommandSpec] = &[CommandSpec {
    id: "subtitle.fixGaps",
    label: "Fix Gaps",
    menu: &["Timeline"],
    shortcut: None,
    params: r#"{"timeline": id, "track": index} → {"fixed": number (gaps of the track made five frames or more), "left": number (gaps still less: a clip beside them would be shorter than 12 frames), "asset": id (the subtitles changed: a track whose file another track shows too gets a copy of its own first)}. Each gap under five frames: the earlier clip ends half the frames it lacks sooner (rounded down), the later one starts the rest later, each only if it stays 12 frames or longer. Only a Blu-ray title whose frame is not 720x480 (HD, PAL) needs the gaps"#,
    enabled: always_enabled,
    run: run_fix_gaps,
    journal: true,
}];

/// A subtitle clip as the track shows it on the timeline: its number among the asset's subtitles, and its times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Clip {
    number: usize,
    start: i64,
    end: i64,
}

/// Fix Gaps: the clips beside each gap of the track of less than five frames are shortened ([`widen`]). Nothing changes
/// (and the subtitles stay the file's) when no clip does.
fn run_fix_gaps(session: &mut Session, params: &Value) -> CommandResult {
    let id = TimelineId(req_u64(params, "timeline")?);
    let track_index = req_usize(params, "track")?;
    let project = &session.project;
    let timeline = project
        .timeline(id)
        .ok_or_else(|| format!("timeline {} does not exist", id.0))?;
    let track = timeline
        .subtitles
        .get(track_index)
        .ok_or_else(|| format!("timeline {} has no subtitle track {track_index}", id.0))?;
    let (num, den) = subtitle_gap_rate(project, timeline).ok_or(
        "only a Blu-ray title whose frame is not 720x480 needs gaps between its subtitles",
    )?;
    let frame = TICKS_PER_SECOND.saturating_mul(i64::from(den)) / i64::from(num.max(1));
    let asset = project
        .assets
        .get(&track.asset)
        .ok_or_else(|| format!("unknown asset: {}", track.asset.0))?;
    // M6.1522: (read as text, they stopped at "expected a start and an end timecode").
    refuse_pictures(
        asset,
        "their times are the file's (Fix Gaps widens the gaps between subtitles of text)",
    )?;
    let shown = track_cues(track, asset, &project.settings).map_err(|error| error.to_string())?;
    let mut clips: Vec<Clip> = shown
        .iter()
        .map(|(number, cue)| Clip {
            number: *number,
            start: cue.start.0,
            end: cue.end.0,
        })
        .collect();
    clips.sort_by_key(|clip| (clip.start, clip.number));
    let before = clips.clone();
    let (fixed, left) = widen(&mut clips, frame);
    if clips == before {
        return Ok(json!({ "fixed": 0, "left": left, "asset": track.asset.0 }));
    }
    let mut params = params.clone();
    if let Some(map) = params.as_object_mut() {
        let _ = map.insert("asset".to_string(), json!(track.asset.0));
    }
    let params = &own_subtitles(session, &params)?;
    let track = track_param(session, params)?;
    let cues = editable_cues(session, params)?;
    for (clip, was) in clips.iter().zip(&before) {
        if clip == was {
            continue;
        }
        let cue = cues
            .get_mut(clip.number)
            .ok_or_else(|| format!("no subtitle {}", clip.number))?;
        let file = (cue.start, cue.end);
        let (from, to) = track
            .in_file(Tick(clip.start), Tick(clip.end))
            .ok_or_else(|| format!("subtitle {} is not shown on the timeline", clip.number))?;
        // An end that stays keeps what the timeline does not show of it.
        cue.start = if clip.start == was.start {
            file.0
        } else {
            from
        };
        cue.end = if clip.end == was.end { file.1 } else { to };
    }
    Ok(json!({ "fixed": fixed, "left": left, "asset": track.asset.0 }))
}

/// Whole frames of `frame` ticks between `earlier` and `later` (fewer than none when they overlap), as the check counts
/// them.
fn frames_between(earlier: Clip, later: Clip, frame: i64) -> i64 {
    later
        .start
        .saturating_sub(earlier.end)
        .div_euclid(frame.max(1))
}

/// Encore's Fix Gaps on `clips` (in their order on the timeline): each gap of fewer than five frames of `frame` ticks
/// lacks `n` frames; the earlier clip ends `n / 2` frames sooner and the later one starts the other `n - n / 2` later,
/// each only when it is still 12 frames or longer after it (a clip that would be shorter stays). The gaps are taken one
/// after another, a clip between two gaps giving to each. Gives how many of the gaps that were less are now five frames
/// or more, and how many are still less.
fn widen(clips: &mut [Clip], frame: i64) -> (usize, usize) {
    let least = i64::from(MIN_SUBTITLE_GAP_FRAMES);
    let frame = frame.max(1);
    let shortest = SHORTEST_FIXED_FRAMES.saturating_mul(frame);
    let (mut fixed, mut left) = (0, 0);
    for at in 1..clips.len() {
        let (Some(earlier), Some(later)) = (clips.get(at - 1).copied(), clips.get(at).copied())
        else {
            continue;
        };
        let lacks = least.saturating_sub(frames_between(earlier, later, frame));
        if lacks <= 0 {
            continue;
        }
        let (sooner, later_by) = (lacks / 2, lacks - lacks / 2);
        // Whether a clip shortened by `by` frames is still 12 frames or longer.
        let keeps = |clip: Clip, by: i64| {
            clip.end
                .saturating_sub(clip.start)
                .saturating_sub(by.saturating_mul(frame))
                >= shortest
        };
        if sooner > 0
            && keeps(earlier, sooner)
            && let Some(clip) = clips.get_mut(at - 1)
        {
            clip.end = clip.end.saturating_sub(sooner.saturating_mul(frame));
        }
        if keeps(later, later_by)
            && let Some(clip) = clips.get_mut(at)
        {
            clip.start = clip.start.saturating_add(later_by.saturating_mul(frame));
        }
        let (Some(earlier), Some(later)) = (clips.get(at - 1).copied(), clips.get(at).copied())
        else {
            continue;
        };
        if frames_between(earlier, later, frame) >= least {
            fixed += 1;
        } else {
            left += 1;
        }
    }
    (fixed, left)
}

#[cfg(test)]
mod tests {
    use super::{Clip, widen};
    use crate::Session;
    use disccraft_project::{BdVideo, DiscKind, SubtitleSpan, SubtitleTrack, Tick, VideoStandard};
    use serde_json::{Value, json};
    use std::error::Error;

    /// The (start, end) of each subtitle of `asset`, in seconds.
    fn times(session: &mut Session, asset: u64) -> Result<Vec<(f64, f64)>, Box<dyn Error>> {
        let value = session.execute("subtitle.cues", &json!({ "asset": asset }))?;
        Ok(value
            .get("cues")
            .and_then(Value::as_array)
            .ok_or("cues")?
            .iter()
            .filter_map(|cue| Some((cue.get("start")?.as_f64()?, cue.get("end")?.as_f64()?)))
            .collect())
    }

    /// Fix Gaps on a track of an HD Blu-ray title: the gap under five frames is widened on both sides, the subtitles
    /// become the project's (the file is left alone), one undo takes it back; a DVD's and a 720x480 Blu-ray's titles
    /// need no gap.
    #[test]
    fn a_tracks_gaps_are_fixed_on_an_hd_blu_ray() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-fix-gaps")?;
        let srt = dir.path().join("en.srt");
        let text = "1\n00:00:01,000 --> 00:00:03,000\nOne\n\n2\n00:00:03,042 --> 00:00:05,000\nTwo\n\n\
                    3\n00:00:10,000 --> 00:00:12,000\nThree\n";
        std::fs::write(&srt, text)?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&srt)?;
        let timeline = session.project.add_empty_timeline(None)?;
        session
            .project
            .timeline_mut(timeline)
            .ok_or("timeline")?
            .subtitles
            .push(SubtitleTrack {
                stream: 0,
                asset,
                language: String::new(),
                group: 0,
                spans: vec![SubtitleSpan {
                    start: Tick(0),
                    end: None,
                    offset: Tick(0),
                }],
            });
        let params = json!({ "timeline": timeline.0, "track": 0 });
        // A DVD, and a 720x480 Blu-ray.
        assert!(session.execute("subtitle.fixGaps", &params).is_err());
        session.project.settings.kind = DiscKind::BluRay;
        session.project.settings.standard = VideoStandard::Ntsc;
        session.project.settings.bd_video = BdVideo::Sd;
        assert!(session.execute("subtitle.fixGaps", &params).is_err());
        session.project.settings.bd_video = BdVideo::Hd1080p23;
        assert_eq!(
            disccraft_dvd::streams::close_subtitles(&session.project).len(),
            1
        );
        let before = times(&mut session, asset.0)?;
        let fixed = session.execute("subtitle.fixGaps", &params)?;
        assert_eq!(
            fixed.get("fixed").and_then(Value::as_u64),
            Some(1),
            "{fixed}"
        );
        assert_eq!(
            fixed.get("left").and_then(Value::as_u64),
            Some(0),
            "{fixed}"
        );
        assert_eq!(session.undo_label(), Some("Fix Gaps"));
        assert!(disccraft_dvd::streams::close_subtitles(&session.project).is_empty());
        let after = times(&mut session, asset.0)?;
        // The gap of one frame lacks four: the first subtitle ends two frames sooner, the second starts two later.
        let frame = 1001.0 / 24000.0;
        assert_eq!(after.len(), 3);
        assert!((after[0].1 - (3.0 - 2.0 * frame)).abs() < 1e-6, "{after:?}");
        assert!(
            (after[1].0 - (3.042 + 2.0 * frame)).abs() < 1e-6,
            "{after:?}"
        );
        assert_eq!(
            (after[0].0, after[1].1, after[2]),
            (1.0, before[1].1, before[2])
        );
        assert_eq!(std::fs::read_to_string(&srt)?, text);
        // Nothing to fix: no change, no undo step.
        let again = session.execute("subtitle.fixGaps", &params)?;
        assert_eq!(again.get("fixed").and_then(Value::as_u64), Some(0));
        session.undo()?;
        assert_eq!(times(&mut session, asset.0)?, before);
        assert_eq!(
            disccraft_dvd::streams::close_subtitles(&session.project).len(),
            1
        );
        assert!(
            session
                .execute(
                    "subtitle.fixGaps",
                    &json!({ "timeline": timeline.0, "track": 1 })
                )
                .is_err()
        );
        Ok(())
    }

    /// A frame of 29.97, in ticks.
    const FRAME: i64 = 8_475_667_200;

    fn clips(times: &[(i64, i64)]) -> Vec<Clip> {
        times
            .iter()
            .enumerate()
            .map(|(number, (start, end))| Clip {
                number,
                start: start * FRAME,
                end: end * FRAME,
            })
            .collect()
    }

    fn frames(clips: &[Clip]) -> Vec<(i64, i64)> {
        clips
            .iter()
            .map(|clip| (clip.start / FRAME, clip.end / FRAME))
            .collect()
    }

    /// Encore CS6's Fix Gaps of each gap of 0 to 6 frames between two clips of two seconds (docs/encore-behavior.md
    /// 9.95): the earlier ends half the frames lacking sooner (rounded down), the later starts the rest later.
    #[test]
    fn a_gap_under_five_frames_is_widened_on_both_sides() {
        for (gap, sooner, later) in [(0, 2, 3), (1, 2, 2), (2, 1, 2), (3, 1, 1), (4, 0, 1)] {
            let mut found = clips(&[(30, 90), (90 + gap, 150)]);
            assert_eq!(widen(&mut found, FRAME), (1, 0), "{gap}");
            assert_eq!(
                frames(&found),
                [(30, 90 - sooner), (90 + gap + later, 150)],
                "{gap}"
            );
        }
        for gap in [5, 6] {
            let mut found = clips(&[(30, 90), (90 + gap, 150)]);
            assert_eq!(widen(&mut found, FRAME), (0, 0), "{gap}");
            assert_eq!(frames(&found), [(30, 90), (90 + gap, 150)]);
        }
    }

    /// A clip that would be shorter than 12 frames stays, and the gap stays less (Encore CS6's, 9.95); the other side
    /// does not take its frames.
    #[test]
    fn a_clip_is_left_12_frames_or_longer() {
        for (times, widened, left) in [
            // 10 frames, a gap of 2, 60 frames: only the later moves (a gap of 4).
            (vec![(0, 10), (12, 72)], vec![(0, 10), (14, 72)], 1),
            // 60, 2, 8: only the earlier (3).
            (vec![(0, 60), (62, 70)], vec![(0, 59), (62, 70)], 1),
            (vec![(0, 10), (12, 22)], vec![(0, 10), (12, 22)], 1),
            // A clip of one frame, then a long one (4).
            (vec![(0, 1), (3, 63)], vec![(0, 1), (5, 63)], 1),
            (vec![(0, 12), (14, 26)], vec![(0, 12), (14, 26)], 1),
            // 13 and 14 frames, no gap: both would be 11.
            (vec![(0, 13), (13, 27)], vec![(0, 13), (13, 27)], 1),
            // 14 and 16: 12 and 13.
            (vec![(0, 14), (14, 30)], vec![(0, 12), (17, 30)], 0),
            // 12 and 18: only the later (3).
            (vec![(0, 12), (12, 30)], vec![(0, 12), (15, 30)], 1),
        ] {
            let mut found = clips(&times);
            assert_eq!(widen(&mut found, FRAME), (1 - left, left), "{times:?}");
            assert_eq!(frames(&found), widened, "{times:?}");
        }
    }

    /// Each gap is taken in turn, a clip between two giving to both (Encore CS6's three clips with gaps of 2); clips
    /// that overlap are moved apart by the frames lacking.
    #[test]
    fn gaps_one_after_another_and_overlaps_are_widened() {
        let mut found = clips(&[(0, 60), (62, 122), (124, 184)]);
        assert_eq!(widen(&mut found, FRAME), (2, 0));
        assert_eq!(frames(&found), [(0, 59), (64, 121), (126, 184)]);
        let mut found = clips(&[(0, 60), (58, 120)]);
        assert_eq!(widen(&mut found, FRAME), (1, 0));
        assert_eq!(frames(&found), [(0, 57), (62, 120)]);
    }
}
