//! M6.830: what a track of a disc's own subtitle pictures (a Blu-ray's `.sup`, a DVD's VobSub) shows on the disc that
//! is built with it, one picture at a time, for the Monitor and the preview.
//!
//! The track is read once and kept as the build has it: a DVD's subpicture units, a Blu-ray's display sets (moved with
//! the timeline's clips, and drawn anew where the disc's frame is another). Only the picture shown is decoded.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use disccraft_project::{DiscKind, SubtitleTrack, Tick};

use crate::source::{SubtitleFile, subtitle_file};
use crate::{DvdError, PgSegment};

/// Ticks in 1/90000 second.
const TICKS: i64 = 2_822_400;

/// One picture of a subtitle track: where it stands in the disc's frame, and its pixels line by line (red, green,
/// blue, alpha, not premultiplied).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitlePicture {
    /// Pixels from the left of the frame.
    pub x: u16,
    /// Lines from the top of the frame.
    pub y: u16,
    /// Pixels in a line.
    pub width: u16,
    /// Lines.
    pub height: u16,
    /// `width` x `height` pixels.
    pub rgba: Vec<[u8; 4]>,
}

/// A track of subtitle pictures, read from its file for one kind of disc and frame.
pub struct PictureTrack {
    /// When each picture shows (90 kHz from the timeline's start), in time order.
    times: Vec<(i64, i64)>,
    pictures: Pictures,
}

/// The pictures, as the disc has them.
enum Pictures {
    /// A DVD's subpicture units, and the colours that their colour numbers stand for.
    Units {
        palette: [[u8; 3]; 16],
        units: Vec<Vec<u8>>,
    },
    /// A Blu-ray's display sets: for each picture the segments that decide it.
    Screens {
        segments: Vec<PgSegment>,
        found: Vec<std::ops::Range<usize>>,
        frame: (u16, u16),
    },
}

impl std::fmt::Debug for PictureTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PictureTrack({} pictures)", self.times.len())
    }
}

/// The most files whose times [`picture_subtitles_end`] remembers.
const KNOWN_FILES: usize = 64;

/// A file's size and time of change (nanoseconds).
type Stamp = Option<(u64, u128)>;

/// When the pictures of a file show (90 kHz, in the file), by its path, the stream, and the stamps of it and of a VobSub's
/// `.sub`; `None` for one that cannot be read.
type Known = Mutex<HashMap<(PathBuf, u8, [Stamp; 2]), Option<Arc<[(i64, i64)]>>>>;

fn stamp(path: &Path) -> Stamp {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    Some((metadata.len(), modified))
}

/// M6.1354: where on the timeline the last picture that `track` shows of the subtitle file `path` (a `.sup`, or the `.idx`
/// of a VobSub) ends: a title goes on to it, as to the end of a subtitle of text (Encore CS6). A last picture without an
/// end of its own (no stop time, nor a later picture that takes its place) is not counted. `None` when the track shows
/// none, or the file cannot be read. The file is read once as it is (its times only: no picture is drawn).
#[must_use]
pub fn picture_subtitles_end(path: &Path, track: &SubtitleTrack) -> Option<Tick> {
    file_times(path, track.stream)?
        .iter()
        .filter_map(|(start, end)| {
            track.on_timeline(
                Tick(start.saturating_mul(TICKS)),
                Tick(end.saturating_mul(TICKS)),
            )
        })
        .map(|(_, end)| end)
        .max()
}

/// M6.1522: when the pictures that `track` shows of the subtitle file `path` (a `.sup`, or the `.idx` of a VobSub) are on
/// the timeline: each one's number among the file's (of its stream) and its start and end there, in the file's order.
/// Those the timeline shows no part of are left out. `None` when the file cannot be read or holds no pictures. The file
/// is read once as it is (its times only, as [`picture_subtitles_end`] reads it).
#[must_use]
pub fn picture_subtitle_times(
    path: &Path,
    track: &SubtitleTrack,
) -> Option<Vec<(usize, Tick, Tick)>> {
    Some(
        file_times(path, track.stream)?
            .iter()
            .enumerate()
            .filter_map(|(number, (start, end))| {
                let (start, end) = track.on_timeline(
                    Tick(start.saturating_mul(TICKS)),
                    Tick(end.saturating_mul(TICKS)),
                )?;
                Some((number, start, end))
            })
            .collect(),
    )
}

/// When each picture of stream `stream` of the file `path` shows (90 kHz, in the file), remembered for the file as it is.
fn file_times(path: &Path, stream: u8) -> Option<Arc<[(i64, i64)]>> {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    let file = subtitle_file(path);
    let stream = if file == SubtitleFile::VobSub {
        stream
    } else {
        0
    };
    let stamps = [
        stamp(path),
        if file == SubtitleFile::VobSub {
            stamp(&path.with_extension("sub"))
        } else {
            None
        },
    ];
    let key = (path.to_path_buf(), stream, stamps);
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(found) = known.lock().ok()?.get(&key) {
        return found.clone();
    }
    let found = std::panic::catch_unwind(|| read_times(path, file, stream))
        .ok()
        .flatten()
        .map(Arc::from);
    let mut known = known.lock().ok()?;
    if known.len() >= KNOWN_FILES {
        known.clear();
    }
    let _ = known.insert(key, found.clone());
    found
}

/// [`file_times`] read from the file.
fn read_times(path: &Path, file: SubtitleFile, stream: u8) -> Option<Vec<(i64, i64)>> {
    match file {
        SubtitleFile::Text => None,
        SubtitleFile::VobSub => {
            let vobsub = crate::vobsub::read_vobsub(path, stream).ok()?;
            let times = crate::vobsub::unit_times(&vobsub.units);
            Some(
                times
                    .into_iter()
                    .map(|(from, to)| (from.saturating_mul(90), to.saturating_mul(90)))
                    .collect(),
            )
        }
        SubtitleFile::Pgs => Some(crate::pgs_spu::shown_times(
            &crate::sup::read_sup(path).ok()?,
        )),
    }
}

/// Whether the subtitle file `path` holds a disc's own pictures (a `.sup`, or the `.idx` of a VobSub), by its name.
#[must_use]
pub fn is_picture_track(path: &Path) -> bool {
    subtitle_file(path) != SubtitleFile::Text
}

impl PictureTrack {
    /// Reads `path` as a disc of `kind` whose frame is `frame` pixels shows it for `track`. It takes as long as the
    /// build needs to load the track (the whole file is read): not for a window's own thread.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is no such track.
    pub fn read(
        path: &Path,
        kind: DiscKind,
        frame: (u16, u16),
        track: &SubtitleTrack,
    ) -> Result<Self, DvdError> {
        match (kind, subtitle_file(path)) {
            (_, SubtitleFile::Text) => Err(DvdError::Invalid(format!(
                "{}: not a file of subtitle pictures",
                path.display()
            ))),
            (DiscKind::BluRay, file) => {
                let segments = if file == SubtitleFile::VobSub {
                    crate::vobsub::vobsub_as_pgs(path, frame, track)?
                } else {
                    crate::pgs_spu::pgs_for_title(crate::sup::read_sup(path)?, frame, track)
                        .map_err(|error| {
                            DvdError::Invalid(format!("{}: {error}", path.display()))
                        })?
                };
                let (times, found) = crate::pgs_spu::screens(&segments)
                    .into_iter()
                    .map(|screen| ((screen.from, screen.to), screen.segments))
                    .unzip();
                Ok(Self {
                    times,
                    pictures: Pictures::Screens {
                        segments,
                        found,
                        frame,
                    },
                })
            }
            (_, file) => {
                let (palette, units) = if file == SubtitleFile::VobSub {
                    let vobsub = crate::vobsub::vobsub_for_dvd(path, frame, track)?;
                    let units = vobsub.units.into_iter();
                    (
                        vobsub.palette,
                        units
                            .map(|(ms, unit)| (ms.saturating_mul(90), unit))
                            .collect(),
                    )
                } else {
                    let pgs = crate::pgs_spu::read_pgs_for_dvd(path, frame.into(), track)?;
                    (pgs.palette, pgs.units)
                };
                Ok(Self::of_units(palette, units))
            }
        }
    }

    /// A DVD's track of `units`, each with its time (90 kHz). A unit shows until its own stop time, at most until the
    /// next takes its place.
    fn of_units(palette: [[u8; 3]; 16], units: Vec<(i64, Vec<u8>)>) -> Self {
        let next: Vec<i64> = units
            .iter()
            .skip(1)
            .map(|(start, _)| *start)
            .chain([i64::MAX])
            .collect();
        let (times, units) = units
            .into_iter()
            .zip(next)
            .map(|((start, unit), next)| {
                let stop = disccraft_spu::decode_spu(&unit)
                    .ok()
                    .and_then(|unit| unit.params.stop_delay)
                    .map_or(i64::MAX, |delay| {
                        start.saturating_add(i64::from(delay) * 1024)
                    });
                ((start, stop.min(next)), unit)
            })
            .unzip();
        Self {
            times,
            pictures: Pictures::Units { palette, units },
        }
    }

    /// Which picture (counted from 0) is shown `at` on the timeline; `None` when there is none then.
    #[must_use]
    pub fn shown_at(&self, at: Tick) -> Option<usize> {
        let now = at.0.saturating_add(TICKS / 2).div_euclid(TICKS);
        let last = self
            .times
            .partition_point(|(start, _)| *start <= now)
            .checked_sub(1)?;
        let (_, end) = self.times.get(last)?;
        (now < *end).then_some(last)
    }

    /// Picture `number`, decoded. `None` when there is no such picture, it shows nothing or it does not decode.
    #[must_use]
    pub fn picture(&self, number: usize) -> Option<SubtitlePicture> {
        match &self.pictures {
            Pictures::Units { palette, units } => {
                let unit = disccraft_spu::decode_spu(units.get(number)?).ok()?;
                let colour = |shown: u8| {
                    let [r, g, b] = palette
                        .get(usize::from(shown >> 4))
                        .copied()
                        .unwrap_or_default();
                    [r, g, b, (shown & 15) * 17]
                };
                Some(SubtitlePicture {
                    x: unit.params.x,
                    y: unit.params.y,
                    width: unit.bitmap.width,
                    height: unit.bitmap.height,
                    rgba: unit.shown().into_iter().map(colour).collect(),
                })
            }
            Pictures::Screens {
                segments,
                found,
                frame,
            } => {
                let segments = segments.get(found.get(number)?.clone())?;
                let picture = crate::pgs_spu::screen(segments, *frame)?;
                Some(SubtitlePicture {
                    x: picture.x,
                    y: picture.y,
                    width: picture.width,
                    height: picture.height,
                    rgba: picture.rgba.iter().collect(),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PictureTrack, SubtitlePicture, is_picture_track};
    use disccraft_project::{AssetId, DiscKind, SubtitleSpan, SubtitleTrack, Tick};
    use disccraft_test_support::TempDir;
    use std::path::{Path, PathBuf};

    fn tenths(at: i64) -> Tick {
        Tick(at * 25_401_600_000)
    }

    fn track(spans: Vec<SubtitleSpan>) -> SubtitleTrack {
        SubtitleTrack {
            stream: 0,
            asset: AssetId(1),
            language: String::new(),
            group: 0,
            spans,
        }
    }

    /// Half a white box, half a red one, 200 x 40 at (800, 900) of 1920 x 1080, from one to three and from five to six
    /// seconds, as a `.sup`.
    fn sup(dir: &Path) -> PathBuf {
        let entry = |id, rgba| disccraft_pgs::rgba_to_entry(id, rgba, 1080);
        let one = |start: u64, end: u64| disccraft_pgs::Subtitle {
            forced: false,
            start: start * 90_000,
            end: end * 90_000,
            x: 800,
            y: 900,
            width: 200,
            height: 40,
            pixels: (0..8000).map(|at| 1 + u8::from(at % 200 >= 100)).collect(),
            palette: vec![
                entry(0, [0; 4]),
                entry(1, [255, 255, 255, 255]),
                entry(2, [255, 0, 0, 255]),
            ],
        };
        let mut file = Vec::new();
        for segment in disccraft_pgs::encode_subtitles(&[one(1, 3), one(5, 6)], 1920, 1080).unwrap()
        {
            file.extend_from_slice(b"PG");
            file.extend_from_slice(&u32::try_from(segment.pts).unwrap().to_be_bytes());
            file.extend_from_slice(&[0; 4]);
            file.extend_from_slice(&segment.data);
        }
        let path = dir.join("film.sup");
        std::fs::write(&path, file).unwrap();
        path
    }

    /// The same picture's halves on a DVD, 80 x 20 at (320, 400) of `lines` lines, at the same times.
    fn vobsub(dir: &Path, lines: u16) -> PathBuf {
        let unit = |seconds: u32| {
            disccraft_spu::encode_spu(
                &disccraft_spu::Bitmap {
                    width: 80,
                    height: 20,
                    pixels: (0..1600).map(|at| 1 + u8::from(at % 80 >= 40)).collect(),
                },
                &disccraft_spu::SpuParams {
                    x: 320,
                    y: 400,
                    colors: [0, 1, 2, 3],
                    alpha: [0, 15, 8, 0],
                    forced: false,
                    stop_delay: Some(disccraft_spu::spu_delay_from_90k(seconds * 90_000)),
                },
            )
            .unwrap()
        };
        let black = ", 000000".repeat(13);
        let header = format!("size: 720x{lines}\npalette: 000000, ffffff, ff0000{black}\n");
        let units = [(1.0, unit(2)), (5.0, unit(1))];
        let (idx, sub) = disccraft_transcode::vobsub_files(&header, Some("en"), &units);
        let path = dir.join("film.idx");
        std::fs::write(&path, idx).unwrap();
        std::fs::write(path.with_extension("sub"), sub).unwrap();
        path
    }

    /// Which picture is shown at each half second of the first seven.
    fn shown(track: &PictureTrack) -> String {
        (0..14)
            .map(|half| track.shown_at(tenths(half * 5)))
            .map(|found| found.map_or('-', |number| if number == 0 { 'a' } else { 'b' }))
            .collect()
    }

    /// The place of a picture, and the colours in the middle of its halves.
    fn halves(picture: &SubtitlePicture) -> ([u16; 4], [[u8; 4]; 2]) {
        let width = usize::from(picture.width);
        let row = usize::from(picture.height / 2) * width;
        (
            [picture.x, picture.y, picture.width, picture.height],
            [1, 3].map(|quarter| picture.rgba[row + width * quarter / 4]),
        )
    }

    fn near(found: [u8; 4], want: [u8; 4]) -> bool {
        found.iter().zip(&want).all(|(a, b)| a.abs_diff(*b) <= 3)
    }

    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn a_tracks_pictures_are_the_discs() {
        let dir = TempDir::new("picture-track").unwrap();
        let sup = sup(dir.path());
        assert!(is_picture_track(&sup) && !is_picture_track(Path::new("film.srt")));
        // A subtitle's end is the next thing's start: 3 s and 6 s show nothing.
        let halves_of = |path: &Path, kind, frame| {
            let found = PictureTrack::read(path, kind, frame, &track(Vec::new())).unwrap();
            // A DVD's stop time is a whole number of 1024 / 90000 s, just before the end.
            assert_eq!(
                shown(&found),
                "--aaaa----bb--",
                "{path:?} {kind:?} {frame:?}"
            );
            assert!(found.picture(2).is_none());
            let first = found.picture(0).unwrap();
            assert_eq!(found.picture(1).unwrap(), first);
            halves(&first)
        };
        use DiscKind::{BluRay, Dvd};
        let (place, [left, right]) = halves_of(&sup, BluRay, (1920, 1080));
        assert_eq!(place, [800, 900, 200, 40]);
        assert!(near(left, WHITE) && near(right, RED), "{left:?} {right:?}");
        let (place, [left, right]) = halves_of(&sup, BluRay, (1280, 720));
        assert_eq!(place, [533, 600, 134, 27]);
        assert!(near(left, WHITE) && near(right, RED), "{left:?} {right:?}");
        let (place, [left, right]) = halves_of(&sup, Dvd, (720, 480));
        assert_eq!(place, [300, 400, 75, 18]);
        assert!(near(left, WHITE) && near(right, RED), "{left:?} {right:?}");

        // A PAL disc's, on both kinds of disc; its red half covers eight fifteenths.
        let idx = vobsub(dir.path(), 576);
        let half_red = [255, 0, 0, 136];
        let (place, [left, right]) = halves_of(&idx, Dvd, (720, 576));
        assert_eq!((place, left, right), ([320, 400, 80, 20], WHITE, half_red));
        let (place, [left, right]) = halves_of(&idx, Dvd, (720, 480));
        assert_eq!((left, right), (WHITE, half_red));
        assert_eq!([place[0], place[1], place[2]], [320, 333, 80]);
        let (place, [left, right]) = halves_of(&idx, BluRay, (1920, 1080));
        assert_eq!(place, [853, 750, 214, 38]);
        assert!(near(left, WHITE) && near(right, half_red), "{right:?}");

        assert!(
            PictureTrack::read(Path::new("a.srt"), Dvd, (720, 480), &track(Vec::new())).is_err()
        );
    }

    /// M6.1354: where the last picture of a track ends on the timeline, from the file's times: a `.sup`'s last display
    /// set, a VobSub's stop time (a whole number of 1024 / 90000 s, just before it), moved with the timeline's clips; a
    /// last picture without an end of its own is not counted.
    #[test]
    fn the_end_of_a_tracks_pictures_is_read_from_their_times() {
        let dir = TempDir::new("picture-track-end").unwrap();
        let whole = track(Vec::new());
        let sup = sup(dir.path());
        assert_eq!(super::picture_subtitles_end(&sup, &whole), Some(tenths(60)));
        let idx = vobsub(dir.path(), 480);
        let end = super::picture_subtitles_end(&idx, &whole).unwrap();
        assert!(tenths(59) < end && end <= tenths(60), "{end:?}");
        let trimmed = track(vec![SubtitleSpan {
            start: tenths(20),
            end: None,
            offset: tenths(-20),
        }]);
        assert_eq!(
            super::picture_subtitles_end(&sup, &trimmed),
            Some(tenths(40))
        );
        let end = super::picture_subtitles_end(&idx, &trimmed).unwrap();
        assert!(tenths(39) < end && end <= tenths(40), "{end:?}");
        // A track that shows none of them.
        let none = track(vec![SubtitleSpan {
            start: tenths(70),
            end: None,
            offset: tenths(0),
        }]);
        assert_eq!(super::picture_subtitles_end(&sup, &none), None);
        // The file written again with a last unit without a stop time: it is read again, and that one is not counted
        // (the one before it ends at its stop time).
        let unit = |stop: Option<u32>| {
            disccraft_spu::encode_spu(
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
                    stop_delay: stop
                        .map(|seconds| disccraft_spu::spu_delay_from_90k(seconds * 90_000)),
                },
            )
            .unwrap()
        };
        let header = format!(
            "size: 720x480\npalette: 000000, ffffff, ff0000{}\n",
            ", 000000".repeat(13)
        );
        let units = [(1.0, unit(Some(2))), (5.0, unit(None))];
        let (text, sub) = disccraft_transcode::vobsub_files(&header, Some("en"), &units);
        std::fs::write(&idx, text).unwrap();
        std::fs::write(idx.with_extension("sub"), sub).unwrap();
        let end = super::picture_subtitles_end(&idx, &whole).unwrap();
        assert!(tenths(29) < end && end <= tenths(30), "{end:?}");
        assert_eq!(
            super::picture_subtitles_end(&dir.join("none.sup"), &whole),
            None
        );
        let srt = dir.join("a.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nA\n").unwrap();
        assert_eq!(super::picture_subtitles_end(&srt, &whole), None);
    }

    /// The pictures move with the timeline's clips, and one of which a part was cut out shows for the rest.
    #[test]
    fn a_tracks_pictures_follow_the_timeline() {
        let dir = TempDir::new("picture-track-spans").unwrap();
        let files = [sup(dir.path()), vobsub(dir.path(), 480)];
        let trimmed = track(vec![SubtitleSpan {
            start: tenths(20),
            end: None,
            offset: tenths(-20),
        }]);
        for (kind, frame) in [
            (DiscKind::BluRay, (1920, 1080)),
            (DiscKind::Dvd, (720, 480)),
        ] {
            for path in &files {
                let found = PictureTrack::read(path, kind, frame, &trimmed).unwrap();
                assert_eq!(shown(&found), "aa----bb------", "{path:?} {kind:?}");
            }
        }
    }
}
