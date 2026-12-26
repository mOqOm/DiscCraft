//! M6.1522: the subtitle commands on a disc's own subtitle pictures (a Blu-ray's `.sup`, a DVD's VobSub `.idx`, M6.830):
//! such a track goes on the disc as it is, and its pictures move, are trimmed and are taken off with the timeline's video
//! clips (M6.820). What needs only their times works on them (`subtitle.cues` lists them); what needs their text, or
//! edits them one by one, says what the file is (the window does not offer it). They were read as a text file and
//! stopped at "expected a start and an end timecode".

use std::path::Path;

use disccraft_project::{Asset, SubtitleTrack, Tick};

/// What edits one subtitle of a track at a time are refused with.
pub(super) const ONE_BY_ONE: &str = "no subtitle is added to it or edited on its own: its pictures move, are trimmed and are taken off with the video clips";

/// What the file of `asset` is when it holds a disc's own subtitle pictures; `None` for one of text.
pub(super) fn pictures_of(asset: &Asset) -> Option<&'static str> {
    let path = Path::new(&asset.path);
    if !disccraft_build::is_picture_track(path) {
        return None;
    }
    let vobsub = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("idx"));
    Some(if vobsub {
        "a DVD's VobSub"
    } else {
        "a Blu-ray's PGS"
    })
}

/// The name of `asset`'s file.
fn file_name(asset: &Asset) -> String {
    Path::new(&asset.path).file_name().map_or_else(
        || asset.path.clone(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// An error saying that `asset` holds a disc's subtitle pictures, and `what` therefore is not done; `Ok` for an asset of
/// text.
pub(super) fn refuse_pictures(asset: &Asset, what: &str) -> Result<(), String> {
    match pictures_of(asset) {
        Some(kind) => Err(format!(
            "{}: a disc's subtitle pictures ({kind}), which go on the disc as they are: {what}",
            file_name(asset)
        )),
        None => Ok(()),
    }
}

/// When the pictures `track` shows of `asset`'s file are on its timeline: each one's number among the file's, its start
/// and its end.
pub(super) fn picture_times(
    asset: &Asset,
    track: &SubtitleTrack,
) -> Result<Vec<(usize, Tick, Tick)>, String> {
    disccraft_build::picture_subtitle_times(Path::new(&asset.path), track)
        .ok_or_else(|| format!("{}: its subtitle pictures cannot be read", file_name(asset)))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{BdVideo, DiscKind, SubtitleTrack, VideoStandard};
    use serde_json::{Value, json};
    use std::error::Error;
    use std::path::Path;

    /// A `.sup` of two pictures of 720 x 480, from 1 s to 2 s and from 3 s to 4.5 s.
    fn sup(path: &Path) -> Result<(), Box<dyn Error>> {
        let entry = |id, rgba| disccraft_pgs::rgba_to_entry(id, rgba, 480);
        let picture = |start: u64, end: u64| disccraft_pgs::Subtitle {
            forced: false,
            start,
            end,
            x: 300,
            y: 400,
            width: 40,
            height: 10,
            pixels: vec![1; 400],
            palette: vec![entry(0, [0; 4]), entry(1, [255, 255, 255, 255])],
        };
        let shown = [picture(90_000, 180_000), picture(270_000, 405_000)];
        let segments = disccraft_pgs::encode_subtitles(&shown, 720, 480)?;
        std::fs::write(path, disccraft_pgs::to_sup(&segments))?;
        Ok(())
    }

    /// A VobSub (`.idx` and `.sub`) of one unit of 8 x 2 pixels from 1.5 s, shown about 2 s.
    fn vobsub(path: &Path) -> Result<(), Box<dyn Error>> {
        let unit = disccraft_spu::encode_spu(
            &disccraft_spu::Bitmap {
                width: 8,
                height: 2,
                pixels: vec![1; 16],
            },
            &disccraft_spu::SpuParams {
                x: 320,
                y: 400,
                colors: [0, 1, 2, 3],
                alpha: [0, 15, 8, 0],
                forced: false,
                stop_delay: Some(disccraft_spu::spu_delay_from_90k(180_000)),
            },
        )?;
        let black = ", 000000".repeat(13);
        let header = format!("size: 720x480\npalette: 000000, ffffff, ff0000{black}\n");
        let (idx, sub) = disccraft_transcode::vobsub_files(&header, Some("en"), &[(1.5, unit)]);
        std::fs::write(path, idx)?;
        std::fs::write(path.with_extension("sub"), sub)?;
        Ok(())
    }

    /// Whether `result` is the error that a disc's subtitle pictures go on the disc as they are, saying `what`.
    /// The command was refused for subtitle pictures of the kind `kind`, saying `what`.
    fn refused(result: Result<Value, String>, kind: &str, what: &str) -> bool {
        result.is_err_and(|error| {
            error.contains(&format!("a disc's subtitle pictures ({kind})"))
                && error.contains(what)
                && !error.contains("timecode")
        })
    }

    /// M6.1522: on a track of a disc's subtitle pictures (a `.sup`, a VobSub), `subtitle.cues` lists each picture's
    /// number and times (of the file, and on the timeline); what needs the text (Export Subtitles, an import into the
    /// track, the file as one to import into another track) or edits one at a time (Add Subtitle, a subtitle clip's
    /// Clear, Fix Gaps) says that they are a disc's subtitle pictures, and changes nothing. Before, every one of them read
    /// the file as text and stopped at "expected a start and an end timecode".
    #[test]
    fn a_discs_subtitle_pictures_are_listed_and_not_edited_as_text() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-picture-subtitle-commands")?;
        let sup_path = dir.path().join("film.sup");
        sup(&sup_path)?;
        let idx_path = dir.path().join("film.idx");
        vobsub(&idx_path)?;
        let srt = dir.path().join("en.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nOne\n")?;
        for (path, kind, times) in [
            (
                &sup_path,
                "a Blu-ray's PGS",
                vec![(0, 1.0, 2.0), (1, 3.0, 4.5)],
            ),
            // (A VobSub picture's stop is counted in 1,024 / 90,000 seconds: 175 of them, 1.991 s.)
            (&idx_path, "a DVD's VobSub", vec![(0, 1.5, 3.491)]),
        ] {
            let mut session = Session::new();
            session.project.settings.kind = DiscKind::BluRay;
            session.project.settings.standard = VideoStandard::Ntsc;
            session.project.settings.bd_video = BdVideo::Hd1080p23;
            let asset = session.project.add_asset(path)?;
            let text = session.project.add_asset(&srt)?;
            let timeline = session.project.add_empty_timeline(None)?;
            session
                .project
                .timeline_mut(timeline)
                .ok_or("timeline")?
                .subtitles
                .push(SubtitleTrack {
                    stream: 0,
                    asset,
                    language: "en".to_owned(),
                    group: 0,
                    spans: Vec::new(),
                });
            let on_track = json!({ "asset": asset.0, "timeline": timeline.0, "track": 0 });
            for params in [json!({ "asset": asset.0 }), on_track.clone()] {
                let listed = session.execute("subtitle.cues", &params)?;
                assert_eq!(listed["pictures"], json!(true), "{path:?}: {listed}");
                assert_eq!(listed["edited"], json!(false), "{path:?}: {listed}");
                let found: Vec<(u64, f64, f64)> = listed["cues"]
                    .as_array()
                    .ok_or("cues")?
                    .iter()
                    .filter_map(|cue| {
                        Some((
                            cue["cue"].as_u64()?,
                            cue["start"].as_f64()?,
                            cue["end"].as_f64()?,
                        ))
                    })
                    .collect();
                assert_eq!(found.len(), times.len(), "{path:?}: {listed}");
                for ((number, start, end), (want, from, to)) in found.iter().zip(&times) {
                    assert_eq!(*number, *want, "{path:?}");
                    assert!(
                        (start - from).abs() < 0.001 && (end - to).abs() < 0.001,
                        "{path:?}: {listed}"
                    );
                }
            }
            let export = json!({ "asset": asset.0, "timeline": timeline.0, "track": 0, "path": dir.path().join("out.srt") });
            assert!(
                refused(
                    session.execute("subtitle.exportSrt", &export),
                    kind,
                    "no text to export"
                ),
                "{path:?}"
            );
            assert!(!dir.path().join("out.srt").exists());
            let add = json!({ "asset": asset.0, "timeline": timeline.0, "track": 0, "start": 0, "end": 254_016_000_000_i64 / 2 });
            assert!(
                refused(session.execute("subtitle.addCue", &add), kind, "on its own"),
                "{path:?}"
            );
            let gaps = json!({ "timeline": timeline.0, "track": 0 });
            assert!(
                refused(session.execute("subtitle.fixGaps", &gaps), kind, "Fix Gaps"),
                "{path:?}"
            );
            let clear = json!({ "timeline": timeline.0, "clips": [{ "kind": "subtitle", "track": 0, "cue": 0 }] });
            assert!(
                refused(
                    session.execute("timeline.clearClips", &clear),
                    kind,
                    "on its own"
                ),
                "{path:?}"
            );
            let into = json!({ "asset": text.0, "timeline": timeline.0, "track": 0 });
            assert!(
                refused(
                    session.execute("subtitle.importToTrack", &into),
                    kind,
                    "a track of their own"
                ),
                "{path:?}"
            );
            // The pictures as the file to import into a track of text.
            session
                .project
                .timeline_mut(timeline)
                .ok_or("timeline")?
                .subtitles
                .push(SubtitleTrack {
                    stream: 0,
                    asset: text,
                    language: "en".to_owned(),
                    group: 0,
                    spans: Vec::new(),
                });
            let from = json!({ "asset": asset.0, "timeline": timeline.0, "track": 1 });
            assert!(
                refused(
                    session.execute("subtitle.importToTrack", &from),
                    kind,
                    "timeline.addSubtitleTrack"
                ),
                "{path:?}"
            );
            // Nothing of the project changed.
            assert!(
                session
                    .project
                    .assets
                    .values()
                    .all(|asset| asset.cues.is_none()),
                "{path:?}"
            );
        }
        Ok(())
    }
}
