//! M6.1500: pictures whose chroma lies between two pixels. MPEG-1 and JPEG (JFIF 1.02, and so Motion JPEG) put each
//! 4:2:0 or 4:2:2 chroma sample across in the middle of the two luma samples it stands for (ITU-T H.273's
//! `ChromaSampleLocType` 1); MPEG-2 (13818-2 6.1.1.8) and H.264 / H.265 (type 0, theirs when a stream says nothing)
//! put it on the first of them, and DiscCraft takes every picture's planes that way (M6.795). Down, both put the
//! chroma of 4:2:0 between two lines. Such a picture's chroma is moved here, behind the reader, half a pixel (a
//! quarter of a chroma sample) to where the others have it, by the Lanczos kernel of "Use Maximum Render Quality": for
//! the disc (the processor's encoders and the hardware encoder alike), the monitor and the thumbnails. MPEG-1's colours
//! had come out half a pixel to the left. (Motion JPEG's reader gives RGB, its colours where they belong: nothing is
//! moved.) The moved samples are 8 bits again: across a gentle slope of colour (less than 2 a sample) a quarter of a
//! sample is less than half a step, and they come back to their numbers. M6.1503: MPEG-1 in an MP4 or QuickTime file,
//! which the media reader names `unknown`, is known by its own sequence header.

use std::path::Path;
use std::sync::Arc;

use craft_media::ByteSource;
use craft_media::isobmff::{self, CodecConfig};
use disccraft_photo::taps::{Enlarge, ONE, Taps, axis_taps_at};
use filmcraft_frame::{AudioBuffer, PixelData, VideoFrame};
use filmcraft_media::{FrameRequest, MediaError, MediaInfo, MediaSource};
use filmcraft_time::Tick;

use crate::mirrored::LastMade;
use crate::resample::in_rows;

/// How far along a picture's chroma samples one that lies on the first of its two pixels is from one that lies between
/// them: a quarter of a sample back.
const TO_THE_FIRST: f64 = -0.25;
/// The most bytes of an MP4 file's first video sample looked through for its sequence header (M6.1503): it starts the
/// sample, and its quantiser matrices make it 140 bytes at most.
const SEQUENCE_BYTES: u64 = 1024;

/// Whether the video a reader gives is coded with its chroma between two pixels, by its codec's name: MPEG-1 and
/// Motion JPEG. (A picture says nothing of it; MPEG-2 and H.264 say it in their own words, and their readers give
/// those names.)
pub(crate) fn is_between(codec: &str) -> bool {
    let codec = codec.to_ascii_uppercase();
    codec.starts_with("MPEG-1") || matches!(&*codec, "MOTION JPEG" | "MJPEG" | "JPEG")
}

/// Whether the video of `path`, which its reader names `codec`, is coded with its chroma between two pixels: by the
/// name ([`is_between`]), or MPEG-1 in an MP4 or QuickTime file, whose reader does not name it (M6.1503).
fn is_between_in(path: &Path, codec: &str) -> bool {
    is_between(codec) || (codec == "unknown" && is_mpeg_1_in_mp4(path))
}

/// M6.1503: whether the video of the MP4 or QuickTime file `path` is MPEG-1: its sample description or its first sample
/// holds a sequence header (ISO/IEC 11172-2 2.4.2.3, the start code `00 00 01 B3`) that is not followed by a sequence
/// extension (ISO/IEC 13818-2 6.2.2.3, the extension start code `00 00 01 B5`, which MPEG-2 puts straight after it).
fn is_mpeg_1_in_mp4(path: &Path) -> bool {
    let Ok(source) = crate::read_trouble::open_file(path) else {
        return false;
    };
    let Ok(file) = isobmff::open(&source) else {
        return false;
    };
    let Some(track) = file
        .track_of_kind(isobmff::TrackKind::Video)
        .and_then(|track| file.tracks.get(track))
    else {
        return false;
    };
    let described = track.entries.first().and_then(|entry| match &entry.codec {
        CodecConfig::Unknown { raw, .. } => sequence_is_mpeg_1(raw),
        _ => None,
    });
    described.or_else(|| {
        let sample = track.samples.first()?;
        let length = u64::from(sample.size).min(SEQUENCE_BYTES);
        let end = sample.offset.checked_add(length)?;
        if end > source.len() {
            return None;
        }
        let mut bytes = vec![0u8; usize::try_from(length).ok()?];
        source.read_at(sample.offset, &mut bytes).ok()?;
        sequence_is_mpeg_1(&bytes)
    }) == Some(true)
}

/// Whether the first sequence header in `bytes` starts MPEG-1 video (no sequence extension after it); `None` without one.
fn sequence_is_mpeg_1(bytes: &[u8]) -> Option<bool> {
    let start_codes = |from: usize| {
        let rest = bytes.get(from..).unwrap_or_default();
        rest.windows(4)
            .enumerate()
            .filter(|(_, window)| window.starts_with(&[0, 0, 1]))
            .filter_map(move |(at, window)| Some((from + at, *window.get(3)?)))
    };
    let (at, _) = start_codes(0).find(|(_, code)| *code == 0xB3)?;
    // (No start code can be inside the header: its marker bit and its matrices' values, never 0, keep it out.)
    let next = start_codes(at + 4).next();
    next.map(|(_, code)| code != 0xB5)
}

/// Whether the pictures of the video of `path` have their chroma moved ([`sited`]): what was made of them before had
/// its colours half a pixel to the left, and is made again (the conversions' and the motion menus' caches name it). Not
/// Motion JPEG's: its reader gives them as RGB, the colours taken from the middle of the two pixels. Opens the file and
/// decodes its first picture the first time, and remembers it with the file's other facts. False for a file that cannot
/// be opened, and for one without video.
#[must_use]
pub fn has_chroma_between(path: &Path) -> bool {
    const FACT: &str = "chroma between";
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    let Ok(source) = crate::source::Source::open(path) else {
        return false;
    };
    let named = source
        .info()
        .video
        .as_ref()
        .is_some_and(|video| is_between_in(path, &video.codec));
    let between = named
        && source
            .video_frame(Tick(0))
            .is_ok_and(|frame| is_halved_across(&frame));
    crate::media_cache::remember(FACT, path, if between { "1" } else { "0" });
    between
}

/// `media`, the reader of `path`, with its pictures' chroma on the first of its two pixels, where its video is coded
/// with it between them ([`is_between_in`]); any other reader as it is.
pub(crate) fn sited(path: &Path, media: Arc<dyn MediaSource>) -> Arc<dyn MediaSource> {
    let between = media
        .info()
        .video
        .as_ref()
        .is_some_and(|video| is_between_in(path, &video.codec));
    if !between {
        return media;
    }
    Arc::new(Sited {
        media,
        made: LastMade::default(),
    })
}

/// A reader whose pictures' chroma is moved onto the first of its two pixels.
struct Sited {
    media: Arc<dyn MediaSource>,
    made: LastMade,
}

impl MediaSource for Sited {
    fn info(&self) -> &MediaInfo {
        self.media.info()
    }

    fn video_frame(&self, request: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
        let frame = self.media.video_frame(request)?;
        if !is_halved_across(&frame) {
            return Ok(frame);
        }
        Ok(self.made.of(frame, on_the_first))
    }

    fn audio(
        &self,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        self.media.audio(start, frames, sample_rate)
    }

    fn audio_stream(
        &self,
        stream: usize,
        start: i64,
        frames: usize,
        sample_rate: u32,
    ) -> Result<AudioBuffer, MediaError> {
        self.media.audio_stream(stream, start, frames, sample_rate)
    }
}

/// Whether `frame` has a chroma sample for every two pixels across (4:2:0 and 4:2:2 Y'CbCr).
fn is_halved_across(frame: &VideoFrame) -> bool {
    let chroma = match &frame.data {
        PixelData::Yuv8 { chroma, .. } | PixelData::Yuv16 { chroma, .. } => *chroma,
        // (M9.182: a decoder's NV12 textures are given only to FilmCraft's GPU layer planner that asks for them, never here.)
        PixelData::Rgba8(_) | PixelData::RgbaF32(_) | PixelData::Nv12(_) => return false,
    };
    chroma.shifts().0 == 1
}

/// `frame` with its chroma moved a quarter of a sample back ([`TO_THE_FIRST`]): each chroma sample then lies on the
/// first of its two pixels. Its luma and alpha are the same planes. One whose planes do not fit its size stays as it
/// is.
fn on_the_first(frame: &VideoFrame) -> VideoFrame {
    let width = (frame.width as usize).div_ceil(2);
    let taps = axis_taps_at(width, width, Enlarge::Lanczos, 1.0, TO_THE_FIRST);
    let data = match &frame.data {
        PixelData::Yuv8 {
            planes: [y, u, v],
            chroma,
            alpha,
        } => {
            let moved = |plane: &[u8]| moved(plane, width, &taps, i64::from(u8::MAX));
            let (Some(u), Some(v)) = (moved(u), moved(v)) else {
                return frame.clone();
            };
            PixelData::Yuv8 {
                planes: [Arc::clone(y), Arc::new(u), Arc::new(v)],
                chroma: *chroma,
                alpha: alpha.clone(),
            }
        }
        PixelData::Yuv16 {
            planes: [y, u, v],
            chroma,
            bits,
            alpha,
        } => {
            let most = (1_i64 << (*bits).clamp(1, 16)) - 1;
            let moved = |plane: &[u16]| moved(plane, width, &taps, most);
            let (Some(u), Some(v)) = (moved(u), moved(v)) else {
                return frame.clone();
            };
            PixelData::Yuv16 {
                planes: [Arc::clone(y), Arc::new(u), Arc::new(v)],
                chroma: *chroma,
                bits: *bits,
                alpha: alpha.clone(),
            }
        }
        PixelData::Rgba8(_) | PixelData::RgbaF32(_) | PixelData::Nv12(_) => return frame.clone(),
    };
    VideoFrame {
        data,
        ..frame.clone()
    }
}

/// A chroma plane of rows `width` samples long, each row filtered by `taps` (one for each of its samples) and kept
/// within 0 and `most`. `None`: a plane that is not whole rows, or taps that do not fit them.
fn moved<T>(plane: &[T], width: usize, taps: &[Taps], most: i64) -> Option<Vec<T>>
where
    T: Copy + Default + Send + Sync + Into<i64> + TryFrom<i64>,
{
    if width == 0 || !plane.len().is_multiple_of(width) || taps.len() != width {
        return None;
    }
    let fits = taps
        .iter()
        .all(|taps| taps.first.saturating_add(taps.weights.len()) <= width);
    if !fits {
        return None;
    }
    let mut out = vec![T::default(); plane.len()];
    in_rows(&mut out, width, |row, line| {
        let Some(source) = plane.get(row * width..(row + 1) * width) else {
            return;
        };
        for (slot, taps) in line.iter_mut().zip(taps) {
            let samples = source.get(taps.first..).unwrap_or_default();
            let sum: i64 = samples
                .iter()
                .zip(&taps.weights)
                .map(|(sample, weight)| (*sample).into() * i64::from(*weight))
                .sum();
            let one = i64::from(ONE);
            let value = (sum + one / 2).div_euclid(one).clamp(0, most);
            if let Ok(value) = T::try_from(value) {
                *slot = value;
            }
        }
    });
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::{is_between, on_the_first, sited};
    use filmcraft_color::{ColorInfo, Matrix, Primaries, Range, Transfer};
    use filmcraft_frame::{AudioBuffer, Chroma, PixelData, VideoFrame};
    use filmcraft_media::{
        FrameRequest, MediaError, MediaInfo, MediaKind, MediaSource, VideoStreamInfo,
    };
    use filmcraft_time::{FrameRate, Tick};
    use std::path::Path;
    use std::sync::Arc;

    /// A picture `width` x 2 of grey luma whose chroma across is `chroma` (sample by sample, both rows, Cb and Cr).
    fn picture(width: u32, chroma: &[u16], kind: Chroma, bits: Option<u32>) -> VideoFrame {
        let rows = if kind == Chroma::C422 { 2 } else { 1 };
        let plane: Vec<u16> = (0..rows).flat_map(|_| chroma.iter().copied()).collect();
        let luma = (width * 2) as usize;
        let data = match bits {
            None => {
                let eight =
                    |plane: &[u16]| Arc::new(plane.iter().map(|&s| s as u8).collect::<Vec<u8>>());
                PixelData::Yuv8 {
                    planes: [Arc::new(vec![128; luma]), eight(&plane), eight(&plane)],
                    chroma: kind,
                    alpha: Some(Arc::new(vec![255; luma])),
                }
            }
            Some(bits) => PixelData::Yuv16 {
                planes: [
                    Arc::new(vec![512; luma]),
                    Arc::new(plane.clone()),
                    Arc::new(plane),
                ],
                chroma: kind,
                bits,
                alpha: None,
            },
        };
        VideoFrame {
            width,
            height: 2,
            data,
            color: ColorInfo {
                primaries: Primaries::Bt709,
                transfer: Transfer::Bt709,
                matrix: Matrix::Bt709,
                range: Range::Limited,
            },
            par: (1, 1),
            pts: Tick(0),
        }
    }

    /// The first chroma plane of `frame` as numbers.
    fn chroma_of(frame: &VideoFrame) -> Vec<i64> {
        match &frame.data {
            PixelData::Yuv8 { planes, .. } => planes[1].iter().map(|&s| i64::from(s)).collect(),
            PixelData::Yuv16 { planes, .. } => planes[1].iter().map(|&s| i64::from(s)).collect(),
            _ => Vec::new(),
        }
    }

    /// M6.1500: chroma that goes up 2 a pixel across, coded between two pixels (sample `c` the value of pixel
    /// `2c + 1/2`: 41 + 4c), lies on the first of them when it is moved (40 + 4c), at 8 and 10 bits, 4:2:0 and 4:2:2;
    /// its ends stay within the samples. The luma and the alpha are the picture's own planes.
    #[test]
    fn chroma_between_two_pixels_is_moved_onto_the_first() {
        let between: Vec<u16> = (0..32).map(|c| 41 + 4 * c).collect();
        for (kind, bits, scale) in [
            (Chroma::C420, None, 1),
            (Chroma::C422, None, 1),
            (Chroma::C420, Some(10), 4),
        ] {
            let coded: Vec<u16> = between.iter().map(|value| value * scale).collect();
            let frame = picture(64, &coded, kind, bits);
            let moved = on_the_first(&frame);
            let chroma = chroma_of(&moved);
            assert_eq!(chroma.len(), chroma_of(&frame).len());
            let scale = i64::from(scale);
            for (c, value) in (0_i64..).zip(&chroma).take(29).skip(3) {
                let wanted = (40 + 4 * c) * scale;
                assert!(
                    (value - wanted).abs() <= scale / 2,
                    "{kind:?} {bits:?}: {c}: {value} for {wanted}"
                );
            }
            assert!(
                chroma
                    .iter()
                    .all(|value| (0..=255 * scale + 3).contains(value))
            );
            match (&frame.data, &moved.data) {
                (
                    PixelData::Yuv8 {
                        planes: a,
                        alpha: x,
                        ..
                    },
                    PixelData::Yuv8 {
                        planes: b,
                        alpha: y,
                        ..
                    },
                ) => {
                    assert!(Arc::ptr_eq(&a[0], &b[0]));
                    assert!(Arc::ptr_eq(x.as_ref().unwrap(), y.as_ref().unwrap()));
                }
                (
                    PixelData::Yuv16 {
                        planes: a, bits: x, ..
                    },
                    PixelData::Yuv16 {
                        planes: b, bits: y, ..
                    },
                ) => {
                    assert!(Arc::ptr_eq(&a[0], &b[0]));
                    assert_eq!(x, y);
                }
                _ => panic!("the samples changed kind"),
            }
        }
        // Full chroma up to the top: kept within the samples (the kernel's lobes would go past them).
        let edge: Vec<u16> = (0..32).map(|c| if c < 16 { 0 } else { 255 }).collect();
        let moved = chroma_of(&on_the_first(&picture(64, &edge, Chroma::C420, None)));
        assert!(moved.iter().all(|value| (0..=255).contains(value)));
        assert_eq!((moved[15], moved[17]), (0, 255), "{moved:?}");
        assert!((190..=210).contains(&moved[16]), "{moved:?}");
    }

    /// A video of one picture, its codec named `codec`.
    struct Film(MediaInfo, Arc<VideoFrame>);

    impl Film {
        fn new(codec: &str, frame: VideoFrame) -> Arc<Self> {
            let info = MediaInfo {
                name: "film".to_owned(),
                kind: MediaKind::Movie,
                duration: Tick(1),
                video: Some(VideoStreamInfo {
                    width: frame.width,
                    height: frame.height,
                    frame_rate: FrameRate { num: 30, den: 1 },
                    par: (1, 1),
                    codec: codec.to_owned(),
                    pixel_format: "yuv420p".to_owned(),
                    color: frame.color,
                    has_alpha: false,
                    bitrate: None,
                    hdr: None,
                    color_assumed: None,
                    dolby_vision: None,
                    dolby_vision_switches: false,
                }),
                audio_streams: Vec::new(),
                container: "AVI".to_owned(),
                start_timecode: None,
                drop_frame_timecode: false,
                file_size: None,
            };
            Arc::new(Self(info, Arc::new(frame)))
        }
    }

    impl MediaSource for Film {
        fn info(&self) -> &MediaInfo {
            &self.0
        }

        fn video_frame(&self, _: FrameRequest) -> Result<Arc<VideoFrame>, MediaError> {
            Ok(Arc::clone(&self.1))
        }

        fn audio(&self, _: i64, _: usize, _: u32) -> Result<AudioBuffer, MediaError> {
            Err(MediaError::NoStream("audio"))
        }
    }

    /// M6.1500: MPEG-1's and Motion JPEG's pictures (by the names the readers give them) have their chroma moved, the
    /// same picture each time it is asked for; MPEG-2's, H.264's and the like, RGB and 4:4:4 come as they are.
    #[test]
    fn mpeg_1_and_motion_jpeg_have_their_chroma_moved() {
        let ramp: Vec<u16> = (0..32).map(|c| 41 + 4 * c).collect();
        for codec in ["MPEG-1 Video", "Motion JPEG", "mjpeg"] {
            assert!(is_between(codec));
            let film = Film::new(codec, picture(64, &ramp, Chroma::C420, None));
            let media = sited(Path::new("film"), film.clone());
            let frame = media.video_frame(FrameRequest::full(Tick(0))).unwrap();
            assert!(!Arc::ptr_eq(&frame, &film.1), "{codec}");
            assert_eq!(chroma_of(&frame)[10], 80, "{codec}");
            let again = media.video_frame(FrameRequest::full(Tick(0))).unwrap();
            assert!(Arc::ptr_eq(&frame, &again));
            // RGB, and chroma for every pixel: as they are.
            let full = picture(32, &ramp, Chroma::C444, None);
            let rgb = VideoFrame {
                data: PixelData::Rgba8(Arc::new(vec![9; 64 * 2 * 4])),
                ..picture(64, &ramp, Chroma::C420, None)
            };
            for frame in [full, rgb] {
                let film = Film::new(codec, frame);
                let given = sited(Path::new("film"), film.clone())
                    .video_frame(FrameRequest::full(Tick(0)))
                    .unwrap();
                assert!(Arc::ptr_eq(&given, &film.1), "{codec}");
            }
        }
        for codec in [
            "MPEG-2",
            "H.264",
            "HEVC",
            "Motion JPEG 2000",
            "JPEG 2000",
            "unknown",
        ] {
            assert!(!is_between(codec), "{codec}");
            let film = Film::new(codec, picture(64, &ramp, Chroma::C420, None));
            let given = sited(Path::new("film"), film.clone())
                .video_frame(FrameRequest::full(Tick(0)))
                .unwrap();
            assert!(Arc::ptr_eq(&given, &film.1), "{codec}");
        }
    }

    /// M6.1500: files that ffmpeg (the oracle) makes of chroma that goes up 1.4 a pixel across (Cb from 128 at the
    /// middle, Cr down from it; read in the middle 80 pixels, where it stays within RGB) and a little down the picture
    /// (so that rounding to 8 bits falls otherwise on each line), halved with each sample where these formats have it:
    /// between its two pixels in Motion JPEG (4:2:0 in an AVI, 4:2:2 in a QuickTime file) and MPEG-1 (in a program
    /// stream, as an elementary stream and in an AVI), on the first in MPEG-2. Opened here, MPEG-1's and MPEG-2's
    /// chroma samples lie on the first of their two pixels: within 0.15 of a pixel of the ramp there, on average
    /// (MPEG-1's were half a pixel further along before, the value between the two). Motion JPEG's reader gives RGB,
    /// its chroma at each pixel the ramp there. Only MPEG-1's pictures are made again. (A gentler ramp does not tell: a
    /// chroma sample moved a quarter of a step of under 2 comes back to the same 8-bit number.) M6.1507: Motion JPEG in
    /// an MP4 file too (4:2:0 and 4:2:2), named Motion JPEG (it was `unknown`, and gave no picture).
    #[test]
    fn opened_mpeg_1_has_its_chroma_on_its_first_pixel() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: no ffmpeg");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("chroma-between").unwrap();
        let (width, height) = (192_usize, 160_usize);
        let (slope, down) = (1.4, 0.017);
        let middle = (width / 2) as f64;
        let ramp = format!(
            "color=c=gray:s={width}x{height}:r=25:d=0.2,format=yuv444p16le,\
             geq=lum=32768:cb=256*(128+{slope}*(X-{middle})+{down}*Y):cr=256*(128-{slope}*(X-{middle})-{down}*Y)"
        );
        let mjpeg = &["-c:v", "mjpeg", "-q:v", "1"][..];
        for (name, (format, siting), args, between) in [
            ("a.avi", ("yuvj420p", "center"), mjpeg, false),
            ("b.mov", ("yuvj422p", "center"), mjpeg, false),
            (
                "c.mpg",
                ("yuv420p", "center"),
                &["-c:v", "mpeg1video", "-q:v", "1", "-f", "mpeg"][..],
                true,
            ),
            (
                "d.m1v",
                ("yuv420p", "center"),
                &["-c:v", "mpeg1video", "-q:v", "1", "-f", "mpeg1video"][..],
                true,
            ),
            (
                "f.avi",
                ("yuv420p", "center"),
                &["-c:v", "mpeg1video", "-q:v", "1"][..],
                true,
            ),
            (
                "e.mpg",
                ("yuv420p", "left"),
                &["-c:v", "mpeg2video", "-q:v", "1", "-f", "mpeg"][..],
                false,
            ),
            // M6.1503: MPEG-1 in an MP4 and a QuickTime file, which the media reader names `unknown`, and MPEG-2.
            (
                "g.mp4",
                ("yuv420p", "center"),
                &["-c:v", "mpeg1video", "-q:v", "1"][..],
                true,
            ),
            (
                "h.mov",
                ("yuv420p", "center"),
                &["-c:v", "mpeg1video", "-q:v", "1"][..],
                true,
            ),
            (
                "i.mp4",
                ("yuv420p", "left"),
                &["-c:v", "mpeg2video", "-q:v", "1"][..],
                false,
            ),
            // M6.1507: Motion JPEG in an MP4 file, which the media reader named `unknown` and did not decode.
            ("j.mp4", ("yuvj420p", "center"), mjpeg, false),
            ("k.mp4", ("yuvj422p", "center"), mjpeg, false),
        ] {
            let path = dir.join(name);
            let full = format.starts_with("yuvj");
            let range = if full { "full" } else { "limited" };
            // The ramp's numbers made full range where the format is (around 128, 224 steps over 255).
            let halve = format!(
                "{ramp},zscale=rangein=limited:range={range}:chromalin=left:chromal={siting},format={format}"
            );
            let made = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &halve])
                .args(args)
                .arg(&path)
                .status()
                .unwrap();
            if !made.success() {
                eprintln!("skipped {name}: ffmpeg could not make it");
                continue;
            }
            let unit = if full { 255.0 / 224.0 } else { 1.0 };
            // Cb and Cr at pixel x of line y (between two lines: y + 0.5).
            let wanted = |(x, y): (f64, f64)| {
                let ramp = (slope * (x - middle) + down * y) * unit;
                [128.0 + ramp, 128.0 - ramp]
            };
            let step = slope * unit;
            let read = (width / 2 - 40)..(width / 2 + 40);
            let source = crate::source::Source::open(&path).unwrap();
            let frame = source
                .video_frame(Tick(0))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            if args == mjpeg {
                let codec = source
                    .info()
                    .video
                    .as_ref()
                    .map(|video| video.codec.clone());
                let named = codec.is_some_and(|codec| super::is_between(&codec));
                assert!(named, "{name}: named Motion JPEG");
            }
            // How far along each of Cb and Cr is on average, in pixels.
            let mut off = [0.0, 0.0];
            let mut count = 0.0;
            match &frame.data {
                PixelData::Rgba8(rgba) => {
                    // The reader's own RGB, its chroma made again by BT.601's full-range matrix (JFIF).
                    for row in 0..height {
                        for x in read.clone() {
                            let at = (row * width + x) * 4;
                            let [r, g, b] = [rgba[at], rgba[at + 1], rgba[at + 2]].map(f64::from);
                            let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
                            let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
                            let [want_cb, want_cr] = wanted((x as f64, row as f64));
                            off[0] += (cb - want_cb) / step;
                            off[1] += (want_cr - cr) / step;
                            count += 1.0;
                        }
                    }
                }
                PixelData::Yuv8 {
                    planes: [_, cb, cr],
                    chroma,
                    ..
                } => {
                    let across = width / 2;
                    let rows = cb.len() / across;
                    let halved = *chroma != Chroma::C422;
                    assert_eq!(rows, if halved { height / 2 } else { height }, "{name}");
                    for row in 0..rows {
                        let y = if halved {
                            2.0 * row as f64 + 0.5
                        } else {
                            row as f64
                        };
                        for c in read.start / 2..read.end / 2 {
                            let (cb, cr) = (cb[row * across + c], cr[row * across + c]);
                            let [want_cb, want_cr] = wanted(((2 * c) as f64, y));
                            off[0] += (f64::from(cb) - want_cb) / step;
                            off[1] += (want_cr - f64::from(cr)) / step;
                            count += 1.0;
                        }
                    }
                }
                _ => panic!("{name}: neither 8-bit Y'CbCr nor RGB"),
            }
            assert!(count > 0.0, "{name}");
            // Half a pixel before (M6.1500). The moved chroma is 8 bits again, which on a steady ramp keeps the same
            // fraction of a step on every sample and rounds it the same way: about 0.07 of a pixel past.
            for off in off.map(|off| off / count) {
                assert!(off.abs() < 0.15, "{name}: {off} pixels along");
            }
            assert_eq!(super::has_chroma_between(&path), between, "{name}");
            assert_eq!(
                super::has_chroma_between(&path),
                between,
                "{name}: remembered"
            );
        }
    }
}
