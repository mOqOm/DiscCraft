//! Render slideshows to DVD-compliant MPEG-2 video and LPCM WAV audio.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use disccraft_mpeg2venc::{Frame420, Standard, rgb_to_frame420};
use filmcraft_time::Tick;
use rayon::prelude::*;

use crate::audio;
use crate::moving_slide::MovingSlide;
use crate::picture::{
    FOUR_THREE, PIPELINE_DEPTH, SIXTEEN_NINE, TakePicture, Target, disc_target, encode_pictures,
    encode_pictures_to, on_the_pictures_threads, picture_pool,
};
use crate::source::Source;
use crate::{TranscodeError, TranscodeOptions, TranscodeOutput, io_error};

#[cfg(test)]
mod black_tail;
mod pieces;
mod viewed;

pub use pieces::{
    PieceCanvas, SlidePiece, picture_stamp, piece_name, section_name, show_part_names,
    slideshow_pieces,
};

pub use viewed::{ShowPictures, SlidePlace, ViewedOn, ViewedShow};

/// M6.1300: where what a show's rendering leaves is kept between renders: the markers of its pieces that are rendered
/// ([`piece_name`]), and an H.264 or HEVC show's sections ([`section_name`]).
pub struct ShowCache<'a> {
    /// The file of a name in the cache (a build's cache notes the names it is asked for and keeps those files, M6.630).
    pub file: &'a dyn Fn(&str) -> PathBuf,
}

/// How a slide's picture fills the frame (Encore's slide "Scale").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideFit {
    /// Scaled to fit inside the frame, the rest black (letterbox / pillarbox).
    #[default]
    ScaleAndMatte,
    /// Scaled to cover the frame, the overflow cut off.
    ScaleAndCrop,
    /// One image pixel per frame pixel, centred; larger pictures are cut, smaller ones get black around.
    NoScale,
}

/// One slideshow slide input.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideInput {
    /// Path to a still image media file.
    pub image: PathBuf,
    /// Display duration in seconds.
    pub seconds: f64,
    /// How the picture fills the frame.
    pub fit: SlideFit,
    /// The transition out of this slide when it differs from the show's (M6.1283: as Encore's; ignored on the last
    /// slide).
    pub transition: Option<Transition>,
    /// Pan and zoom while the slide is up (Encore's slide effect); `None` holds the picture still.
    pub motion: Option<Motion>,
    /// The picture's alpha channel is ignored (Encore's Interpret Footage ▸ Ignore Alpha Channel): every pixel is
    /// opaque, not composited over black.
    pub opaque: bool,
    /// The disc waits at the slide's end until the viewer moves on (Encore's Manual Advance): the slide ends on its
    /// own picture, and the transition out of it comes whole after the cut (M6.802).
    pub held: bool,
}

impl SlideInput {
    /// M6.1430: black for `seconds`, after the last slide: a show whose sound is longer than its slides goes on in black to
    /// the end of the sound, as Encore's (docs/encore-behavior.md 9.105). It has no picture file, and the slide before it
    /// is cut to it.
    #[must_use]
    pub fn black(seconds: f64) -> Self {
        Self {
            image: PathBuf::new(),
            seconds,
            fit: SlideFit::default(),
            transition: None,
            motion: None,
            opaque: false,
            held: false,
        }
    }

    /// Whether it is [`SlideInput::black`].
    fn is_black(&self) -> bool {
        self.image.as_os_str().is_empty()
    }
}

/// A slide's pan and zoom: the picture is scaled by up to [`MOTION_SCALE`] and travels across the room that
/// leaves, from one place to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    /// Where the frame is on the picture at the start: -1, 0 or 1 across (at its left edge, its middle, its right
    /// edge) and down (top, middle, bottom). Encore's "West to East" goes from (-1, 0) to (1, 0), its "Northwest to
    /// Center" from (-1, -1) to (0, 0).
    pub from: (i8, i8),
    /// Where the frame is on the picture at the end, as [`Motion::from`].
    pub to: (i8, i8),
    /// 1 grows the picture (zoom in), -1 shrinks it back to its size (zoom out), 0 keeps its size.
    pub zoom: i8,
}

/// How much a slide's picture is enlarged at the far end of a zoom (and all through a pan without zoom, which
/// needs room to travel in). M6.1273: 1.15, as Encore CS6's DVD of a 4:3 slide measured (the picture's width from
/// 705 to 810 pixels; 1.12 before).
const MOTION_SCALE: f32 = 1.15;

impl Motion {
    /// Whether the picture moves at all.
    #[must_use]
    pub fn moves(self) -> bool {
        self.from != self.to || self.zoom != 0
    }

    /// The scale of the picture and where its centre sits (in frame widths and heights from the frame's centre)
    /// at `t` from 0 (the first frame that shows the slide, in the transition into it when there is one) to 1 (the
    /// last, at the end of the transition out of it: [`Show::moment_of_lead`]). The frame shows the part of the slide
    /// (as fitted into the frame) of `1 / scale` its size around that point.
    ///
    /// M6.1273: as Encore moves it: the picture's place on the frame (its edges) goes evenly from where it is at the
    /// start (at the start's scale, the frame at [`Motion::from`]) to where it is at the end, so a pan with a zoom in
    /// starts from the whole picture and ends at the far side, enlarged.
    #[must_use]
    pub fn at(self, t: f32) -> (f32, f32, f32) {
        let t = t.clamp(0.0, 1.0);
        let (first, last) = match self.zoom.signum() {
            1 => (1.0, MOTION_SCALE),
            -1 => (MOTION_SCALE, 1.0),
            // No zoom: enlarged all the way when the picture pans, as it is otherwise.
            _ if self.from != self.to => (MOTION_SCALE, MOTION_SCALE),
            _ => (1.0, 1.0),
        };
        let scale = first + (last - first) * t;
        // The picture's centre on the frame, in frame sizes from its centre, with the frame at the picture's `side`:
        // the picture sticks out the other way by all its room.
        let middle = |side: i8, scale: f32| -f32::from(side.signum()) * (scale - 1.0) / 2.0;
        let along = |from: i8, to: i8| {
            let start = middle(from, first);
            start + (middle(to, last) - start) * t
        };
        // The point of the picture at the frame's centre.
        (
            scale,
            -along(self.from.0, self.to.0) / scale,
            -along(self.from.1, self.to.1) / scale,
        )
    }
}

/// Where a picture lands in the output frame; it may stick out (negative x / y, or a size past the frame) and is
/// then cut to the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    x: i64,
    y: i64,
    width: u32,
    height: u32,
}

/// A transition between consecutive slides (Encore's slideshow transitions: M6.1283, all seventeen of Encore CS6 at
/// the settings it starts them with, drawn by [`crate::transitions`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlideTransition {
    /// A hard cut.
    #[default]
    None,
    /// The next slide fades in over the previous one.
    CrossDissolve,
    /// The previous slide fades to black, then the next fades in.
    DipToBlack,
    /// The next slide wipes in from the left.
    Wipe,
    /// The next slide comes in through a ragged edge from the top left to the bottom right.
    GradientWipe,
    /// The next slide is uncovered by a hand that turns once round the middle from nine o'clock.
    ClockWipe,
    /// The next slide grows from the top left corner.
    Zoom,
    /// The next slide pushes the previous one out to the right.
    Push,
    /// The next slide slides in from the left over the previous one.
    Slide,
    /// The previous slide is turned over like a page from its bottom left corner.
    PageTurn,
    /// The next slide is stretched in from the left as the previous one is squeezed to the right.
    CrossStretch,
    /// The next slide is stretched in from the left over the previous one.
    Stretch,
    /// The next slide, stretched wide, narrows to its width as it fades in.
    StretchIn,
    /// As [`SlideTransition::StretchIn`] (Encore's two look the same).
    StretchOut,
    /// The next slide opens from a line across the middle as it narrows to its width.
    StretchOver,
    /// The two slides turn as two sides of a cube.
    CubeSpin,
    /// The previous slide tumbles away into the middle, turning once.
    TumbleAway,
    /// The next slide comes in through a circle that grows from the top left corner.
    IrisRound,
}

/// The transition at every cut of a slideshow and its length. The transition is centred on the cut: half of it
/// takes the end of the previous slide, half the start of the next, so the slides keep their in points. After a slide
/// that is held ([`SlideInput::held`]) it takes the start of the next slide only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    /// Which transition.
    pub kind: SlideTransition,
    /// Its length in seconds (0 or `None` means a hard cut).
    pub seconds: f64,
    /// M6.1286: Encore's options of it (direction, reverse, border, soft edges, position).
    pub options: crate::transitions::Options,
}

impl Transition {
    /// A hard cut.
    pub const NONE: Transition = Transition {
        kind: SlideTransition::None,
        seconds: 0.0,
        options: crate::transitions::Options::FIRST,
    };
}

/// The longest transition, in seconds (longer requests are cut to this).
const MAX_TRANSITION_SECONDS: f64 = 10.0;

/// M6.1338: 24 frames a second (a 1080p or 720p Blu-ray's), whose transitions and pans Encore runs a frame ahead
/// ([`transition_alpha`], [`Show::moment_of_lead`]).
const FILM: (u64, u64) = (24, 1);

const OUTPUT_WIDTH: u32 = 720;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Geometry {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Render a slideshow into one MPEG-2 video elementary stream and one WAV file.
///
/// Each slide is opened as a one-frame video source, letterboxed or pillarboxed to
/// the DVD frame, converted once to 4:2:0, and encoded for its time to the nearest
/// frame. A single encoder is used for the whole show; a closed GOP starts on each
/// slide's first frame, where its cell begins (M6.802).
///
/// The audio clips play one after another, transcoded to a 48 kHz stereo 16-bit WAV cut to the show length;
/// with `loop_audio` they start over until the show ends, otherwise silence pads the rest. Without clips a
/// silent WAV of the show's length is written.
#[allow(clippy::too_many_arguments)]
pub fn render_slideshow(
    slides: &[SlideInput],
    transition: Transition,
    audio: &[PathBuf],
    loop_audio: bool,
    (video_out, audio_out): (&Path, &Path),
    (options, fields): (&TranscodeOptions, bool),
    kept: Option<&ShowCache<'_>>,
    progress: &mut dyn FnMut(f32),
) -> Result<TranscodeOutput, TranscodeError> {
    if options.video_bitrate == 0 {
        return Err(unsupported("video bitrate must be non-zero"));
    }

    let max_bitrate = if options.max_bitrate == 0 {
        options.video_bitrate
    } else {
        options.max_bitrate.max(options.video_bitrate)
    };

    let (frame_counts, total_frames, total_seconds) =
        validate_slides(slides, fps(options.standard))?;
    // M6.1300: the pieces, known before they are drawn.
    let canvas = PieceCanvas::Disc {
        standard: options.standard,
        wide: options.wide,
        fields,
    };
    let parts = kept
        .map(|_| pieces::ShowParts::of(slides, transition, canvas))
        .transpose()?;

    let frames = encode_slideshow_video(
        slides,
        &frame_counts,
        transition,
        video_out,
        (options, fields),
        max_bitrate,
        total_frames,
        progress,
    )?;

    write_slideshow_audio(audio, loop_audio, audio_out, total_seconds)?;
    // M6.1300: every piece was drawn.
    if let (Some(kept), Some(parts)) = (kept, parts) {
        parts.mark_drawn(kept);
    }

    Ok(TranscodeOutput {
        video: video_out.to_path_buf(),
        audio: Some(audio_out.to_path_buf()),
        frames,
    })
}

/// A slideshow's sound alone, as [`render_slideshow`] writes it beside the pictures: the clips one after another
/// (or silence) as a 48 kHz stereo 16-bit WAV of the show's length. For a disc whose pictures are made in another
/// format ([`render_slideshow_hd`]).
///
/// # Errors
///
/// When the slides' lengths are out of range or a clip cannot be read.
pub fn render_slideshow_audio(
    slides: &[SlideInput],
    audio: &[PathBuf],
    loop_audio: bool,
    audio_out: &Path,
    standard: Standard,
) -> Result<(), TranscodeError> {
    let (_, _, total_seconds) = validate_slides(slides, fps(standard))?;
    write_slideshow_audio(audio, loop_audio, audio_out, total_seconds)
}

/// Render a slideshow's pictures for an HD Blu-ray disc: H.264 of `options`' size and rate on a 16:9 frame
/// (square pixels; M6.1302: an SD Blu-ray's on a DVD's frame, [`hd_canvas`]) to `es_out`, its access-unit index in
/// `index_out` (as [`crate::hd::transcode_h264`] writes them). The slides are placed, held and mixed as
/// [`render_slideshow`] does; the audio is [`render_slideshow_audio`]'s. M6.1292: on an interlaced stream ([`crate::hd::HdOptions::has_fields`]) the
/// transitions are drawn field by field, as Encore's. M6.1300: with `kept`, the markers of the pieces are left there, and
/// an H.264 or HEVC show is encoded section by section, each section kept there and taken from there when it is the same
/// ([`crate::hd::sections`]): the stream is the same as one encoded whole.
/// Returns the number of frames.
///
/// # Errors
///
/// When a slide cannot be read or the pictures cannot be encoded.
pub fn render_slideshow_hd(
    slides: &[SlideInput],
    transition: Transition,
    (es_out, index_out): (&Path, &Path),
    options: &crate::hd::HdOptions,
    kept: Option<&ShowCache<'_>>,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    let canvas = hd_canvas(options);
    let (frame_counts, total_frames, _) = validate_slides(slides, canvas.fps)?;
    let parts = kept
        .map(|_| pieces::ShowParts::of(slides, transition, PieceCanvas::Hd(options)))
        .transpose()?;
    let black = black_after(slides, &frame_counts, canvas)?;
    let encode =
        |frames: Range<u64>, encoder: &mut crate::hd::H264Frames, written: &mut dyn FnMut(u64)| {
            // M6.1588: the black after the last slide ends every stream that has it (the show's, its last section's, and
            // a part of it encoded again), and is written to its end at once.
            let (drawn, black) = match &black {
                Some((start, rgb)) if frames.end > *start => {
                    let run = frames.start.max(*start)..frames.end.min(total_frames);
                    (frames.start..run.start, Some((run, rgb)))
                }
                _ => (frames, None),
            };
            let mut done = 0u64;
            let mut shown = None;
            for_each_frame(
                slides,
                &frame_counts,
                transition,
                canvas,
                drawn,
                &mut |rgb, still| {
                    // M6.925: a slide's own picture is converted once, not for every frame it is held.
                    if still.is_some() && still == shown {
                        encoder.push_again()?;
                    } else {
                        encoder.push_rgb(rgb)?;
                    }
                    shown = still;
                    done = done.saturating_add(1);
                    written(done);
                    crate::check_stop()
                },
            )?;
            if let Some((run, rgb)) = black {
                let count = run.end.saturating_sub(run.start);
                encoder.push_rgb_to_end(rgb, count)?;
                written(done.saturating_add(count));
            }
            crate::check_stop()
        };
    // M6.1292: an interlaced stream's two fields are two moments in the transitions, coded and their colours made as
    // such (a moving menu's are so too). M6.1313: an NTSC SD Blu-ray's the bottom one first.
    let top_first = canvas.fields.then_some(!canvas.bottom_first);
    let starts = slide_starts(&frame_counts);
    let sectioned = match (kept, &parts) {
        (Some(kept), Some(parts)) if !parts.sections.is_empty() => Some((kept, parts)),
        _ => None,
    };
    let (data, units) = match sectioned {
        // M6.1300: section by section, those kept taken as they are.
        Some((kept, parts)) => {
            let mut sections = Vec::with_capacity(parts.sections.len());
            let mut wanted = Vec::new();
            for (frames, key) in &parts.sections {
                let file = (kept.file)(&section_name(*key));
                let count = frames.end.saturating_sub(frames.start);
                match crate::hd::sections::Section::read(&file, count) {
                    Some(section) => sections.push((frames.start, Some(section))),
                    None => {
                        sections.push((frames.start, None));
                        wanted.push((frames.clone(), file));
                    }
                }
            }
            let to_make: u64 = wanted
                .iter()
                .map(|(frames, _)| frames.end.saturating_sub(frames.start))
                .sum();
            let mut made = 0_u64;
            for (frames, file) in wanted {
                let mut section = crate::hd::H264Frames::of_fields(options, top_first)?;
                section.start_at(frames.start);
                encode(frames.clone(), &mut section, &mut |written| {
                    report_progress(progress, made.saturating_add(written), to_make);
                })?;
                made = made.saturating_add(frames.end.saturating_sub(frames.start));
                let section = section.finish_section()?;
                section.keep(&file);
                if let Some(place) = sections
                    .iter_mut()
                    .find(|(first, kept)| *first == frames.start && kept.is_none())
                {
                    place.1 = Some(section);
                }
            }
            let sections = sections
                .into_iter()
                .map(|(first, section)| {
                    section
                        .map(|section| (first, section))
                        .ok_or_else(|| TranscodeError::Encode("a section is missing".to_string()))
                })
                .collect::<Result<Vec<_>, TranscodeError>>()?;
            let joined = crate::hd::sections::join(sections, options)?;
            let restarts = crate::hd::restart_frames(&starts);
            crate::hd::in_time(
                joined,
                (options, top_first, &restarts),
                &mut |frames, encoder| encode(frames, encoder, &mut |_| {}),
            )?
        }
        None => {
            let mut encoder = crate::hd::H264Frames::of_fields(options, top_first)?;
            encoder.set_gop_starts(&starts)?;
            encode(0..total_frames, &mut encoder, &mut |written| {
                report_progress(progress, written, total_frames);
            })?;
            encoder.finish_in_time(&mut |frames, encoder| encode(frames, encoder, &mut |_| {}))?
        }
    };
    std::fs::write(es_out, &data).map_err(|error| io_error(es_out, error))?;
    crate::hd::write_h264_index(index_out, &units)?;
    // M6.1300: every piece was drawn, now or into a section kept.
    if let (Some(kept), Some(parts)) = (kept, &parts) {
        parts.mark_drawn(kept);
    }
    progress(1.0);
    Ok(total_frames)
}

/// M6.1658: what a show's pictures are made of, for what they may take of a disc before they are coded ([`show_room`],
/// [`show_room_hd`]): its groups of pictures, those of the black after its slides, and the frames that change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShowRoom {
    /// The show's frames.
    pub frames: u64,
    /// Its frames a second.
    pub fps: (u64, u64),
    /// The most frames of a group of pictures (one starts on each slide's first frame).
    pub longest: u64,
    /// The groups of pictures of its slides: of each, its frames in groups of [`ShowRoom::longest`].
    pub groups: u64,
    /// The groups of the black after its last slide ([`SlideInput::black`]).
    pub black_groups: u64,
    /// The frames of its transitions.
    pub turning: u64,
    /// The frames of its slides that pan or zoom (out of the transitions), and how many such slides it has.
    pub panning: (u64, u64),
    /// The most bytes a group of a picture held still takes, whatever the picture and the rate; `None`: as much as the
    /// rate gives it ([`still_group_bytes`]).
    pub still_group: Option<u64>,
    /// At a rate that gives a group less than [`ShowRoom::still_group`], the most a group of a held picture takes of what
    /// the rate gives it, per mille (H.264's encoder keeps near its rate there); `None`: [`ShowRoom::still_group`] at any
    /// rate (SD MPEG-2's took up to 2.7 times what the rate gave it at 1.17 Mbit/s, within its VBV buffer).
    pub rate_share: Option<u64>,
    /// The groups counted more for the start of the show (SD MPEG-2's second group came out larger than the others).
    pub start_groups: u64,
    /// The most bytes a group of the black takes.
    pub black_group: u64,
}

impl ShowRoom {
    /// The most bytes the show's video takes when it is coded at `bitrate` (bit/s) on average, as measured
    /// ([`still_group_bytes`]): each group of a held picture as much as [`ShowRoom::still_group`] (also where the rate
    /// gives it less: the encoder does not keep to so little with such pictures), or [`ShowRoom::rate_share`] of what the
    /// rate gives it where that is less, or as the rate gives it without one, and [`ShowRoom::start_groups`] more of them;
    /// each
    /// group of the black as much as [`ShowRoom::black_group`]; each frame of a transition twice the rate's share of a
    /// frame (the rate control lends a picture up to twice its share from those that took less: a transition of a second
    /// between pictures of noise took 0.89 to 1.39 seconds of the rate); a slide that pans or zooms its frames' share
    /// and two groups' more (it took the rate, and up to 5 % more after a held one); no more than the rate gives the
    /// whole show (one that pans all through takes about that).
    #[must_use]
    pub fn most_bytes(&self, bitrate: u32) -> u64 {
        let (num, den) = (self.fps.0.max(1) as f64, self.fps.1.max(1) as f64);
        let frame = f64::from(bitrate) / 8.0 * den / num;
        let group = frame * self.longest as f64;
        let still = match (self.still_group, self.rate_share) {
            (Some(most), Some(per_mille)) => (most as f64).min(group * per_mille as f64 / 1000.0),
            (Some(most), None) => most as f64,
            (None, _) => group,
        };
        let black = group.min(self.black_group as f64);
        let groups = self.groups.saturating_add(self.start_groups) as f64;
        let (panning, pans) = self.panning;
        let bytes = still * groups
            + black * self.black_groups as f64
            + 2.0 * frame * self.turning as f64
            + frame * panning as f64
            + 2.0 * group * pans as f64;
        let whole = frame * self.frames as f64;
        // `as` saturates; bytes of a disc.
        bytes.min(whole).max(0.0) as u64
    }
}

/// M6.1658: [`ShowRoom`] of a show rendered as [`render_slideshow`] renders it with `options`, whose fields are drawn as two
/// moments when `fields` (a DVD's, or an SD Blu-ray's MPEG-2).
///
/// # Errors
///
/// When the slides' lengths are out of range.
pub fn show_room(
    slides: &[SlideInput],
    transition: Transition,
    (options, fields): (&TranscodeOptions, bool),
) -> Result<ShowRoom, TranscodeError> {
    let canvas = disc_canvas(options.standard, options.wide, fields);
    let max_bitrate = if options.max_bitrate == 0 {
        options.video_bitrate
    } else {
        options.max_bitrate.max(options.video_bitrate)
    };
    let longest = u64::from(crate::picture::gop_size(options, max_bitrate));
    let pixels = u64::from(canvas.width).saturating_mul(u64::from(canvas.height));
    let coding = Coding::Mpeg2 { hd: false };
    room_of(
        slides,
        transition,
        canvas,
        longest,
        still_group_bytes(coding, pixels),
    )
}

/// M6.1658: [`ShowRoom`] of a show rendered as [`render_slideshow_hd`] renders it with `options`.
///
/// # Errors
///
/// When the slides' lengths are out of range.
pub fn show_room_hd(
    slides: &[SlideInput],
    transition: Transition,
    options: &crate::hd::HdOptions,
) -> Result<ShowRoom, TranscodeError> {
    let canvas = hd_canvas(options);
    let longest = u64::from(crate::hd::longest_gop(options));
    let pixels = u64::from(options.width).saturating_mul(u64::from(options.height));
    let coding = match options.codec {
        crate::hd::HdCodec::Mpeg2 => Coding::Mpeg2 { hd: true },
        crate::hd::HdCodec::H264 => Coding::H264,
        crate::hd::HdCodec::Hevc => Coding::Hevc,
    };
    room_of(
        slides,
        transition,
        canvas,
        longest,
        still_group_bytes(coding, pixels),
    )
}

/// How a show's pictures are coded, for [`still_group_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coding {
    /// DiscCraft's MPEG-2: an SD format's (MP@ML), or an HD one's (MP@HL, MP@H-14).
    Mpeg2 { hd: bool },
    /// H.264.
    H264,
    /// HEVC.
    Hevc,
}

/// M6.1658: the most bytes a group of pictures of a picture held still takes in `coding` with `pixels` a frame (`None`: as
/// much as the rate gives it) and of what a rate gives it, the most a group of black takes, and the groups counted more
/// for the start of a show.
/// Measured with the costliest of pictures, noise over the whole frame (six 1920 x 1080 pictures of it, in slides of 10, 6
/// and 2 seconds, at 1.17 to 8 Mbit/s on a DVD and an SD Blu-ray and 3.5 to 32 Mbit/s on a Blu-ray):
///
/// - SD MPEG-2 (a DVD's, an SD Blu-ray's): the I picture takes no more than nine tenths of the VBV buffer, and the P and B
///   pictures after it little: a group of a still came out 233,899 to 265,305 bytes (NTSC and PAL, frames and fields; the
///   second of a show up to 373,130 after a first of about 190,000), whatever the rate above 3.4 Mbit/s; below, about the
///   rate's share at 1.98 to 2.37 Mbit/s and more than it at less (at 1.17 Mbit/s, 144,369 to 236,333 bytes, of a share of
///   88,000): no more than above. Here 1.25 VBV buffers (286,720 bytes), and a group more for the start of a show. A
///   group of black:
///   10,667 to 13,659 bytes; here 0.06 bytes a pixel (20,736 bytes on NTSC).
/// - H.264: a group of a still came out the same at 4.5 Mbit/s as at 25 (it is coded as finely as it is coded): 0.99 bytes
///   a pixel of an SD Blu-ray's (341,444 bytes), 0.83 of 720p, 0.74 of 1080i, 0.90 of 1080p, the first of a show less:
///   here 1.1. M6.1662: but a noise of the frame's own size takes more of an SD Blu-ray's, whose groups after the first
///   came out 1.53 to 1.60 bytes a pixel (552,236 bytes of 720 x 480 of ffmpeg's noise at 853 x 480, NTSC 16:9; 528,763
///   at 720 x 480, 4:3; 635,188 of 720 x 576 at 768 x 576, PAL 4:3; the 1920 x 1080 noise above, scaled down to it, 1.27),
///   and the estimate of a slide of it held 4 seconds was 0.81 of the disc; of HD no more (0.83 of 720p, 0.72 to 0.74 of
///   1080 of noise of their size): here 1.8 of SD, 1.1 of HD. Where the rate gives a group less, about what it gives
///   (720p's at 4.5 Mbit/s), and more at its least rates (1.19 times at 3.5 Mbit/s, 1.25 at 3.0): here no more than 1.5
///   times. A group of black:
///   2,825 to 4,870 bytes (SD to 1080i); here a hundredth of a byte a pixel and 4 KiB.
/// - HD MPEG-2 took more the more rate it had (1080i: 1.0 to 2.0 MB a group at 24 Mbit/s, two thirds of its rate): as the
///   rate gives it. A group of black: 41,334 to 66,977 bytes (720p, 1080i); here 0.06 bytes a pixel.
/// - HEVC is not measured: as the rate gives it, its black too.
fn still_group_bytes(coding: Coding, pixels: u64) -> Measured {
    let share = |per_mille: u64| pixels.saturating_mul(per_mille) / 1000;
    let measured = |still_group, rate_share, black_group, start_groups| Measured {
        still_group,
        rate_share,
        black_group,
        start_groups,
    };
    match coding {
        Coding::Mpeg2 { hd: false } => {
            let vbv = disccraft_mpeg2venc::encoder::Format::Sd.vbv_bits() / 8;
            measured(Some(vbv.saturating_mul(5) / 4), None, share(60), 1)
        }
        Coding::Mpeg2 { hd: true } => measured(None, None, share(60), 0),
        Coding::H264 => {
            let most = if pixels <= SD_PIXELS {
                share(1800)
            } else {
                share(1100)
            };
            measured(Some(most), Some(1500), share(10).saturating_add(4096), 0)
        }
        Coding::Hevc => measured(None, None, u64::MAX, 0),
    }
}

/// M6.1662: the most pixels of an SD frame (PAL's), whose H.264 takes more a pixel ([`still_group_bytes`]).
const SD_PIXELS: u64 = 720 * 576;

/// What [`still_group_bytes`] found of a coding ([`ShowRoom`]'s fields of the same names).
#[derive(Debug, Clone, Copy)]
struct Measured {
    still_group: Option<u64>,
    rate_share: Option<u64>,
    black_group: u64,
    start_groups: u64,
}

/// [`ShowRoom`] of `slides` on `canvas`, in groups of `longest` frames at most, its groups taking what was `measured`.
fn room_of(
    slides: &[SlideInput],
    transition: Transition,
    canvas: Canvas,
    longest: u64,
    measured: Measured,
) -> Result<ShowRoom, TranscodeError> {
    let (frame_counts, frames, _) = validate_slides(slides, canvas.fps)?;
    let longest = longest.max(1);
    let mut room = ShowRoom {
        frames,
        fps: canvas.fps,
        longest,
        groups: 0,
        black_groups: 0,
        turning: 0,
        panning: (0, 0),
        still_group: measured.still_group,
        rate_share: measured.rate_share,
        black_group: measured.black_group,
        start_groups: measured.start_groups,
    };
    for (slide, count) in slides.iter().zip(&frame_counts) {
        let groups = count.div_ceil(longest);
        if slide.is_black() {
            room.black_groups = room.black_groups.saturating_add(groups);
        } else {
            room.groups = room.groups.saturating_add(groups);
        }
    }
    let plan = Plan::new(slides, &frame_counts, transition, canvas);
    let pans = |slide: usize| {
        slides
            .get(slide)
            .and_then(|slide| slide.motion)
            .is_some_and(Motion::moves)
    };
    room.panning.1 = (0..slides.len()).filter(|slide| pans(*slide)).count() as u64;
    for frame in 0..frames {
        match plan.recipe(frame) {
            Some(Recipe::Cut { .. }) => room.turning = room.turning.saturating_add(1),
            Some(Recipe::Own { slide, .. }) if pans(slide) => {
                room.panning.0 = room.panning.0.saturating_add(1);
            }
            _ => {}
        }
    }
    Ok(room)
}

/// M6.1588: where the black after the last slide starts ([`SlideInput::black`]), and its picture on `canvas` (as the slide
/// draws it); `None` without it.
fn black_after(
    slides: &[SlideInput],
    frame_counts: &[u64],
    canvas: Canvas,
) -> Result<Option<(u64, Vec<u8>)>, TranscodeError> {
    let Some(last) = slides.len().checked_sub(1) else {
        return Ok(None);
    };
    if !slides.get(last).is_some_and(SlideInput::is_black) {
        return Ok(None);
    }
    let Some(start) = slide_starts(frame_counts).get(last).copied() else {
        return Ok(None);
    };
    match slides.get(last).map(|slide| OpenSlide::new(slide, canvas)) {
        Some(Ok(OpenSlide::Still(rgb))) => Ok(Some((start, rgb))),
        Some(Err(error)) => Err(error),
        _ => Ok(None),
    }
}

/// Each slide's frames, their sum, and the show's length in seconds. M6.802: a slide starts on the frame nearest to its
/// time, the lengths before it added up, where the disc's cells and chapters start. Each slide's length rounded by
/// itself had drifted from them: 6 seconds are 179.82 frames, and the fortieth slide came a quarter of a second after
/// its time.
fn validate_slides(
    slides: &[SlideInput],
    fps: (u64, u64),
) -> Result<(Vec<u64>, u64, f64), TranscodeError> {
    if slides.is_empty() {
        return Err(unsupported("slideshow has no slides"));
    }

    let mut frame_counts = Vec::with_capacity(slides.len());
    let mut total_frames = 0u64;
    let mut total_seconds = 0f64;

    for slide in slides {
        let own = frames_for_seconds(slide.seconds, fps)
            .ok_or_else(|| unsupported("slide duration out of range"))?;
        if own == 0 {
            return Err(unsupported("slide duration too short"));
        }

        total_seconds += slide.seconds;
        if !total_seconds.is_finite() || total_seconds < 0.0 {
            return Err(unsupported("slideshow duration out of range"));
        }
        // At least one frame, however short the slides are.
        let first_after = total_frames
            .checked_add(1)
            .ok_or_else(|| unsupported("slideshow frame count overflow"))?;
        let end = frames_for_seconds(total_seconds, fps)
            .ok_or_else(|| unsupported("slideshow duration out of range"))?
            .max(first_after);
        frame_counts.push(end.saturating_sub(total_frames));
        total_frames = end;
    }

    if total_frames == 0 {
        return Err(unsupported("slideshow has no output frames"));
    }

    Ok((frame_counts, total_frames, total_seconds))
}

/// The first frame of each slide.
fn slide_starts(frame_counts: &[u64]) -> Vec<u64> {
    frame_counts
        .iter()
        .scan(0_u64, |next, frames| {
            let start = *next;
            *next = next.saturating_add(*frames);
            Some(start)
        })
        .collect()
}

/// The frames a slideshow is drawn on: their size, the shape they are shown at, and their rate.
#[derive(Clone, Copy)]
struct Canvas {
    width: u32,
    height: u32,
    target: Target,
    fps: (u64, u64),
    /// Whether they are drawn on the pictures' threads, away from the slices of an encoder that works at the same time.
    beside: bool,
    /// M6.1292: whether each frame is two fields shown one after the other (an HD Blu-ray's 1080i), the transitions
    /// drawn field by field as Encore's ([`field_alpha`]).
    fields: bool,
    /// M6.1313: of two fields, whether the bottom one is shown first (an NTSC SD Blu-ray's, as Encore's): the earlier
    /// moment is drawn on its odd lines ([`weave`]).
    bottom_first: bool,
}

/// The canvas of a DVD's slides (and an SD Blu-ray's of MPEG-2): M6.1279, the slides in the middle 704 pixels of the 720
/// (702 on PAL, M6.1282), as Encore puts them. M6.1313: an SD Blu-ray's (`fields`) drawn field by field as its H.264's
/// ([`hd_canvas`]; Encore's two are the same pictures), an NTSC one's bottom field first. A DVD's whole frames, each at
/// one moment, as Encore's DVD project draws them (M6.1351, docs/encore-behavior.md 9.93: M6.1338 had drawn them field by
/// field and mixed the two fields, as Encore's DVD built from its Blu-ray project is).
fn disc_canvas(standard: Standard, wide: bool, fields: bool) -> Canvas {
    Canvas {
        width: OUTPUT_WIDTH,
        height: output_height(standard),
        target: disc_target(standard, wide),
        fps: fps(standard),
        beside: true,
        fields,
        bottom_first: fields && standard == Standard::Ntsc,
    }
}

/// The canvas of a Blu-ray's slides encoded with `options` ([`render_slideshow_hd`]): a 16:9 frame; M6.1292, two fields
/// on an interlaced stream. M6.1302: an SD Blu-ray's frame (720 x 480 or 720 x 576, M10.41) is a DVD's: shown 4:3 unless
/// it is 16:9, the slides in its middle 704 (702) pixels, as Encore places them on its SD Blu-ray (they had been placed
/// as on a 16:9 frame, a 4:3 slide 540 pixels wide, too narrow on a 4:3 disc).
fn hd_canvas(options: &crate::hd::HdOptions) -> Canvas {
    Canvas {
        width: options.width,
        height: options.height,
        target: crate::hd::sd_standard(options.width, options.height)
            .map_or(SIXTEEN_NINE, |standard| disc_target(standard, options.wide)),
        fps: (u64::from(options.fps_num), u64::from(options.fps_den)),
        beside: false,
        fields: options.has_fields(),
        bottom_first: options.bottom_first(),
    }
}

impl Canvas {
    /// The shape of the frames' pixels on the screen, width over height (M6.1286: Iris Round's circle is round there):
    /// the frame's shape over its size.
    fn pixel(self) -> f32 {
        // `as` is exact enough for a shape.
        let shape = self.target.num as f64 / self.target.den.max(1) as f64;
        let pixel = shape * f64::from(self.height) / f64::from(self.width.max(1));
        if pixel.is_finite() && pixel > 0.0 {
            pixel as f32
        } else {
            1.0
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_slideshow_video(
    slides: &[SlideInput],
    frame_counts: &[u64],
    transition: Transition,
    video_out: &Path,
    (options, fields): (&TranscodeOptions, bool),
    max_bitrate: u32,
    total_frames: u64,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    let canvas = disc_canvas(options.standard, options.wide, fields);
    // M6.802: a closed GOP on each slide's first frame, where its cell starts.
    let options = TranscodeOptions {
        gop_starts: slide_starts(frame_counts),
        ..options.clone()
    };
    // M6.1588: a DVD's black after the last slide, held.
    if !canvas.fields
        && let Some((start, rgb)) = black_after(slides, frame_counts, canvas)?
        && start > 0
        && start < total_frames
    {
        let black = rgb_to_frame420(
            canvas_side(canvas.width)?,
            canvas_side(canvas.height)?,
            &rgb,
        )
        .map_err(|error| TranscodeError::Encode(error.to_string()))?;
        let show = (slides, frame_counts, transition, canvas);
        let held = held_black(
            show,
            (start, &black),
            video_out,
            (&options, max_bitrate),
            total_frames,
            progress,
        )?;
        if held {
            return Ok(total_frames);
        }
    }
    // M6.803: coded as a title's video is (its GOPs, B pictures and rate control). M6.1313: an SD Blu-ray's two fields
    // as two moments, an NTSC one's bottom field first; a DVD's whole frames.
    encode_pictures(
        &mut |_, take| each_frame420(slides, frame_counts, transition, canvas, 0..u64::MAX, take),
        canvas.fields.then_some(!canvas.bottom_first),
        video_out,
        &options,
        max_bitrate,
        total_frames,
        progress,
    )?;
    Ok(total_frames)
}

/// A side of `canvas` (pixels) as a frame's.
fn canvas_side(side: u32) -> Result<u16, TranscodeError> {
    u16::try_from(side).map_err(|_| unsupported("output frame too large"))
}

/// The most bytes of the I picture that a DVD's black after a slideshow's last slide is held with (as a still in a
/// title's video is, dvd's `MOST_OF_A_STILL`).
const MOST_OF_THE_BLACK: usize = 56 * 1024;

/// M6.1588: [`encode_slideshow_video`] of a DVD's show whose last slide is the black after the others (from frame `start`,
/// `black` as the encoder takes it): the frames before it encoded as a stream of their own, and the black's held after
/// them, in groups as long as the encoder's, each of an I picture and P pictures that repeat it, as a still goes on
/// in a title's video ([`disccraft_mpeg2venc::hold_still`]). The black had been encoded picture by picture: the 21
/// seconds after a 9-second show took longer than its slides. `false`, with the file to be written again, when the
/// black cannot be held so.
fn held_black(
    (slides, frame_counts, transition, canvas): (&[SlideInput], &[u64], Transition, Canvas),
    (start, black): (u64, &Frame420),
    video_out: &Path,
    (options, max_bitrate): (&TranscodeOptions, u32),
    total_frames: u64,
    progress: &mut dyn FnMut(f32),
) -> Result<bool, TranscodeError> {
    const SEQUENCE_END: [u8; 4] = [0, 0, 1, 0xB7];
    let options = TranscodeOptions {
        gop_starts: options
            .gop_starts
            .iter()
            .copied()
            .filter(|first| *first < start)
            .collect(),
        ..options.clone()
    };
    let io = |error: std::io::Error| io_error(video_out, error);
    let mut writer = BufWriter::new(File::create(video_out).map_err(io)?);
    // The pictures of the slides' last group (decoding order, each with the headers before it).
    let mut group: Vec<Vec<u8>> = Vec::new();
    let share = start as f32 / total_frames.max(1) as f32;
    encode_pictures_to(
        &mut |piece| {
            // The end of the stream: after the black.
            if piece == SEQUENCE_END {
                return Ok(());
            }
            if starts_a_group(piece) {
                group.clear();
            }
            group.push(piece.to_vec());
            writer.write_all(piece).map_err(io)
        },
        &mut |_, take| each_frame420(slides, frame_counts, transition, canvas, 0..start, take),
        None,
        &options,
        (max_bitrate, None),
        start,
        &mut |fraction| progress(fraction * share),
    )?;
    let units: Vec<&[u8]> = group.iter().map(Vec::as_slice).collect();
    let count = usize::try_from(total_frames.saturating_sub(start)).unwrap_or(usize::MAX);
    let longest = usize::from(crate::picture::gop_size(&options, max_bitrate));
    let held = units.first().and_then(|first| {
        disccraft_mpeg2venc::hold_still(&units, first, black, (count, longest), MOST_OF_THE_BLACK)
    });
    let Some(held) = held.filter(|held| held.len() == count) else {
        return Ok(false);
    };
    for picture in &held {
        crate::check_stop()?;
        writer.write_all(&picture.data).map_err(io)?;
    }
    writer.write_all(&SEQUENCE_END).map_err(io)?;
    writer.flush().map_err(io)?;
    progress(1.0);
    Ok(true)
}

/// Whether `picture` (a coded picture with the headers before it) starts a group of pictures.
fn starts_a_group(picture: &[u8]) -> bool {
    // The headers before the picture's own (13818-2 6.2.3: 00 00 01 00).
    let mut at = 0;
    while let Some(code) = picture.get(at..).and_then(|rest| {
        rest.windows(4)
            .position(|code| code.starts_with(&[0, 0, 1]))
    }) {
        let place = at.saturating_add(code);
        match picture.get(place.saturating_add(3)) {
            Some(0xB8) => return true,
            Some(0x00) | None => return false,
            _ => at = place.saturating_add(4),
        }
    }
    false
}

/// Gives every frame of a slideshow on `canvas` that is one of `frames` to `take` as an encoder wants it, with its number.
/// They are made on a thread of their own, a few ahead of `take`.
fn each_frame420(
    slides: &[SlideInput],
    frame_counts: &[u64],
    transition: Transition,
    canvas: Canvas,
    frames: Range<u64>,
    take: &mut TakePicture<'_>,
) -> Result<(), TranscodeError> {
    let width = u16::try_from(canvas.width).map_err(|_| unsupported("output width too large"))?;
    let height =
        u16::try_from(canvas.height).map_err(|_| unsupported("output height too large"))?;
    let (sender, made) = std::sync::mpsc::sync_channel(PIPELINE_DEPTH);
    let first = frames.start;
    std::thread::scope(|scope| {
        // M6.1095: not on the pictures' threads, as it was, but giving them its pictures one by one: it waits for the
        // slides, which are opened there, and for the encoder. Two shows at a time on a PC with two such threads (up to
        // eleven logical processors) had both of them, and their slides were never opened.
        let maker = scope.spawn(move || {
            // A slide's own picture is converted once, not for every frame it is held.
            let mut held: Option<(usize, Arc<Frame420>)> = None;
            for_each_frame(
                slides,
                frame_counts,
                transition,
                canvas,
                frames,
                &mut |rgb, still| {
                    let frame = match (still, &held) {
                        (Some(index), Some((at, frame))) if *at == index => Arc::clone(frame),
                        // M6.1313: two fields' colours each of their own lines.
                        _ => Arc::new(
                            on_the_pictures_threads(|| {
                                if canvas.fields {
                                    disccraft_mpeg2venc::rgb_to_frame420_fields(width, height, rgb)
                                } else {
                                    rgb_to_frame420(width, height, rgb)
                                }
                            })
                            .map_err(|error| TranscodeError::Encode(error.to_string()))?,
                        ),
                    };
                    held = still.map(|index| (index, Arc::clone(&frame)));
                    // A closed channel: `take` failed or was stopped, and its error is the one told.
                    sender
                        .send(frame)
                        .map_err(|_| TranscodeError::Encode("the encoder stopped".to_string()))
                },
            )
        });
        // Dropped before the maker is waited for, so that it sees the channel closed when `take` fails.
        let taken = (first..).zip(made).try_for_each(|(number, frame)| {
            #[cfg(test)]
            FRAMES_TAKEN.with(|taken| taken.set(taken.get().saturating_add(1)));
            take(number, &frame)
        });
        let made = maker
            .join()
            .unwrap_or_else(|_| Err(TranscodeError::Encode("a slide crashed".to_string())));
        taken.and(made)
    })
}

#[cfg(test)]
thread_local! {
    /// M6.1588: the frames of a show [`each_frame420`] gave an encoder on this thread.
    static FRAMES_TAKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// M6.1588: the frames of a show [`each_frame420`] gave an encoder on this thread (for tests).
#[cfg(test)]
fn frames_taken() -> u64 {
    FRAMES_TAKEN.with(std::cell::Cell::get)
}

/// The slides opened before they are shown, two at a time: reading a photo of many pixels takes about as long as coding
/// the pictures of a few seconds.
const OPENED_AHEAD: usize = 2;

/// Calls `frame` with every picture of a slideshow on `canvas` that is one of `frames`, in order: each slide held for its
/// frames, the transitions mixed in at the cuts. `frame(rgb, still)` gets `still` = the slide's index when the picture is
/// the slide itself (the same picture as the frame before, unless the slide just started), `None` for a mixed one.
/// M6.925: the slides are opened on threads of their own, [`OPENED_AHEAD`] of the one shown.
fn for_each_frame(
    slides: &[SlideInput],
    frame_counts: &[u64],
    transition: Transition,
    canvas: Canvas,
    frames: Range<u64>,
    frame: &mut dyn FnMut(&[u8], Option<usize>) -> Result<(), TranscodeError>,
) -> Result<(), TranscodeError> {
    let plan = Plan::new(slides, frame_counts, transition, canvas);
    let needed = slides_drawn(&plan, frames.clone());
    std::thread::scope(|scope| {
        // (One waits to be put in while another is in the channel.)
        let (sender, opened) = std::sync::mpsc::sync_channel(OPENED_AHEAD - 1);
        scope.spawn(move || {
            for index in needed {
                let Some(slide) = slides.get(index) else {
                    break;
                };
                let opening = scope.spawn(move || {
                    let _turn = disccraft_photo::Turn::to_read(&slide.image);
                    let open = || OpenSlide::new(slide, canvas);
                    picture_pool().map_or_else(open, |pool| pool.install(open))
                });
                // A closed channel: the show ended early, for an error that is told already.
                if sender.send((index, opening)).is_err() {
                    break;
                }
            }
        });
        // Owned by this closure, so that an early return closes the channel before the threads are waited for.
        let opened = opened;
        let mut open = || {
            opened
                .recv()
                .ok()
                .and_then(|(index, opening)| Some((index, opening.join().ok()?)))
                .map_or_else(
                    || Err(TranscodeError::Encode("a slide crashed".to_string())),
                    |(index, slide)| slide.map(|slide| (index, slide)),
                )
        };
        show_slides(&plan, frames, (&mut open, frame))
    })
}

/// M6.1300: what one frame of a show is drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recipe {
    /// Slide `slide`'s own picture, `lead` frames from the first one that shows it ([`Show::moment_of_lead`]).
    Own { slide: usize, lead: u64 },
    /// The transition at the cut into slide `cut`, `at` of its `frames`: from the slide before it, `from` frames from the
    /// first one that shows that, to slide `cut`, `to` frames from the first one that shows it.
    Cut {
        cut: usize,
        from: u64,
        to: u64,
        at: u64,
        frames: u64,
    },
}

impl Recipe {
    /// The slides it is drawn from, the first and the last.
    fn slides(self) -> (usize, usize) {
        match self {
            Self::Own { slide, .. } => (slide, slide),
            Self::Cut { cut, .. } => (cut.saturating_sub(1), cut),
        }
    }
}

/// M6.1300: a show's frames laid out: the slides each one shows, and the transitions at the cuts.
struct Plan<'a> {
    slides: &'a [SlideInput],
    /// The transition at the cut into each slide: the one out of the slide before it (M6.1283: as Encore's), the show's
    /// unless that slide has its own. None leads into the first slide.
    cuts: Vec<Transition>,
    /// The show's own (for a cut past the slides).
    transition: Transition,
    show: Show<'a>,
    /// The first frame of each slide.
    starts: Vec<u64>,
    canvas: Canvas,
}

impl<'a> Plan<'a> {
    fn new(
        slides: &'a [SlideInput],
        frame_counts: &'a [u64],
        transition: Transition,
        canvas: Canvas,
    ) -> Self {
        let cuts: Vec<Transition> = (0..slides.len())
            .map(|index| {
                // M6.1430: the last slide is cut to the black after it.
                if slides.get(index).is_some_and(SlideInput::is_black) {
                    return Transition::NONE;
                }
                index
                    .checked_sub(1)
                    .and_then(|before| slides.get(before))
                    .and_then(|slide| slide.transition)
                    .unwrap_or(transition)
            })
            .collect();
        let halves: Vec<u64> = cuts
            .iter()
            .map(|cut| transition_half_frames(*cut, canvas.fps))
            .collect();
        let held: Vec<bool> = slides.iter().map(|slide| slide.held).collect();
        Self {
            slides,
            show: Show {
                cuts: cut_frames(frame_counts, &halves, &held),
                frames: frame_counts,
                late: canvas.fps.1 == 1001,
                film: canvas.fps == FILM,
                held,
            },
            cuts,
            transition,
            starts: slide_starts(frame_counts),
            canvas,
        }
    }

    /// What frame `frame` of the show is drawn from; `None` past its end.
    fn recipe(&self, frame: u64) -> Option<Recipe> {
        let slide = self
            .starts
            .partition_point(|start| *start <= frame)
            .checked_sub(1)?;
        let position = frame.checked_sub(*self.starts.get(slide)?)?;
        let frames = self.show.length(slide);
        if position >= frames {
            return None;
        }
        let after = slide.saturating_add(1);
        let (into, out) = (self.show.cut(slide), self.show.cut(after));
        let lead = into.before.saturating_add(position);
        // Within the transition at the cut before this slide.
        if position < into.after
            && let Some(before) = slide.checked_sub(1)
        {
            let from = self
                .show
                .cut(before)
                .before
                .saturating_add(self.show.length(before))
                .saturating_add(position);
            return Some(Recipe::Cut {
                cut: slide,
                from,
                to: lead,
                at: into.before.saturating_add(position),
                frames: into.frames(),
            });
        }
        // Within the one after it.
        if frames.saturating_sub(position) <= out.before && after < self.slides.len() {
            let at = position.saturating_sub(frames.saturating_sub(out.before));
            return Some(Recipe::Cut {
                cut: after,
                from: lead,
                to: at,
                at,
                frames: out.frames(),
            });
        }
        Some(Recipe::Own { slide, lead })
    }

    /// The picture (RGB) of `recipe`, with the slides it is drawn from as `slide` gives them, and the index of the slide
    /// when it is the slide's own still picture (the same picture as the frame before, unless the slide just started).
    fn draw<'s>(
        &self,
        recipe: Recipe,
        slide: &dyn Fn(usize) -> Option<&'s OpenSlide>,
    ) -> Result<(std::borrow::Cow<'s, [u8]>, Option<usize>), TranscodeError> {
        let canvas = self.canvas;
        let open = |index: usize| {
            slide(index).ok_or_else(|| TranscodeError::Encode("a slide was not opened".to_string()))
        };
        match recipe {
            Recipe::Own { slide: index, lead } => {
                let current = open(index)?;
                let now = slide_fields(current, &self.show, (index, lead), canvas)?;
                // M6.1294: a moving slide's two fields, each at its own moment, as Encore's 1080i Blu-ray.
                if now.bottom.is_some() {
                    let width = usize::try_from(canvas.width).unwrap_or(0);
                    let woven = weave(
                        now.top().to_vec(),
                        now.bottom(),
                        (width, canvas.bottom_first),
                    );
                    return Ok((woven.into(), None));
                }
                // A moving slide is a new picture every frame; a still one is the same as the frame before.
                Ok((now.top, (!current.moves()).then_some(index)))
            }
            Recipe::Cut {
                cut,
                from,
                to,
                at,
                frames,
            } => {
                let before = cut.saturating_sub(1);
                let from = slide_fields(open(before)?, &self.show, (before, from), canvas)?;
                let to = slide_fields(open(cut)?, &self.show, (cut, to), canvas)?;
                // M6.1294: each field of a moving slide at its own moment.
                let top = (from.top(), to.top());
                let bottom = (from.bottom.is_some() || to.bottom.is_some())
                    .then(|| (from.bottom(), to.bottom()));
                let transition = self.cuts.get(cut).copied().unwrap_or(self.transition);
                let mix = || cut_frame(transition, (top, bottom), (at, frames), canvas);
                // M6.1430: where the canvas's pictures are made ([`OpenSlide::drawn`]).
                let mixed = if canvas.beside {
                    on_the_pictures_threads(mix)
                } else {
                    mix()
                };
                Ok((mixed.into(), None))
            }
        }
    }
}

/// [`for_each_frame`] with the slides that `open` gives, each once and in order: those that `frames`' recipes draw from.
fn show_slides(
    plan: &Plan<'_>,
    frames: Range<u64>,
    (open, frame): (
        &mut dyn FnMut() -> Result<(usize, OpenSlide), TranscodeError>,
        &mut dyn FnMut(&[u8], Option<usize>) -> Result<(), TranscodeError>,
    ),
) -> Result<(), TranscodeError> {
    // The slides opened, from the first one a frame still draws from (at most the two of a cut and the one after).
    let mut opened: std::collections::VecDeque<(usize, OpenSlide)> =
        std::collections::VecDeque::new();
    for number in frames {
        let Some(recipe) = plan.recipe(number) else {
            break;
        };
        let (first, last) = recipe.slides();
        while opened.front().is_some_and(|(index, _)| *index < first) {
            let _ = opened.pop_front();
        }
        while opened.back().is_none_or(|(index, _)| *index < last) {
            opened.push_back(open()?);
        }
        let find = |index: usize| {
            opened
                .iter()
                .find(|(at, _)| *at == index)
                .map(|(_, slide)| slide)
        };
        let (picture, still) = plan.draw(recipe, &find)?;
        frame(&picture, still)?;
    }
    Ok(())
}

/// The slides the frames `frames` of `plan` are drawn from, in order.
fn slides_drawn(plan: &Plan<'_>, frames: Range<u64>) -> Vec<usize> {
    let mut wanted: Vec<usize> = Vec::new();
    for number in frames {
        let Some(recipe) = plan.recipe(number) else {
            break;
        };
        let (first, last) = recipe.slides();
        for index in first..=last {
            if wanted.last().is_none_or(|known| *known < index) {
                wanted.push(index);
            }
        }
    }
    wanted
}

/// The frames a transition takes on the two sides of its cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct CutFrames {
    before: u64,
    after: u64,
}

impl CutFrames {
    fn frames(self) -> u64 {
        self.before.saturating_add(self.after)
    }
}

/// The frames of a show's slides and what the transitions at its cuts take of them.
struct Show<'a> {
    /// The transition into each slide ([`cut_frames`]).
    cuts: Vec<CutFrames>,
    /// Each slide's frames, from cut to cut.
    frames: &'a [u64],
    /// M6.1302: whether a moving slide keeps the time of Encore's DVD and interlaced Blu-ray at 29.97 frames a second (a
    /// rate of 1001): a frame late ([`Show::moment_of_lead`]).
    late: bool,
    /// M6.1338: whether a moving slide keeps the time of Encore's Blu-ray at 24 frames a second ([`FILM`]): a frame
    /// ahead ([`Show::moment_of_lead`]).
    film: bool,
    /// Whether each slide is held (Manual Advance): the disc stops on its last frame.
    held: Vec<bool>,
}

impl Show<'_> {
    fn cut(&self, slide: usize) -> CutFrames {
        self.cuts.get(slide).copied().unwrap_or_default()
    }

    fn length(&self, slide: usize) -> u64 {
        self.frames.get(slide).copied().unwrap_or(0)
    }

    /// The frames that show slide `slide`, over which it pans and zooms ([`Show::moment_of_lead`]): its own and the
    /// transitions' parts on the other sides of its cuts.
    fn shown(&self, slide: usize) -> u64 {
        // Only the transition after a held slide lies whole after its cut.
        let out = self.cut(slide.saturating_add(1));
        let seen_after = if out.before == 0 { 0 } else { out.after };
        self.cut(slide)
            .before
            .saturating_add(self.length(slide))
            .saturating_add(seen_after)
    }

    /// [`Show::moment_of_lead`] `position` frames from the cut before the slide, of the whole frame.
    #[cfg(test)]
    fn moment(&self, slide: usize, position: u64) -> f32 {
        self.moment_of_lead(slide, self.cut(slide).before.saturating_add(position), None)
    }

    /// How far through the frames that show it slide `slide` is `position` frames from the first one that shows it: 0
    /// at the first, 1 at the last. M6.801: the transitions' parts that show it on the other sides of its cuts count,
    /// so a slide that pans or zooms does it all the time it is seen (it had stood still at the cut until its own
    /// frames began, and again from their end). M6.802: a held slide has done it all when the disc stops on it, and
    /// stays so in the transition the viewer starts. M6.1294: of one of the frame's two fields (`Some(bottom)`, on a
    /// canvas of fields): the fields share the slide's time evenly, the bottom one half a frame after the top one, as
    /// Encore's 1080i Blu-ray pans and zooms (field `f` of the `n` frames that show it `f / (2 n - 1)` of the way).
    /// (M6.1313: `bottom` is the second field in time, the top one where the bottom one comes first.)
    /// M6.1302: at 29.97 frames a second ([`Show::late`]) as Encore's SD Blu-ray and DVD: a slide that a transition
    /// brings in starts moving at the transition's second frame (third field, where the transition starts to move), and
    /// every slide but a held one comes to its end on the frame (field) after its last one (`(p - 1) / (n - 1)` of a
    /// frame `p`, `(f - 2) / (2 n - 2)` of a field `f`; the first slide of the show, and one after a cut without a
    /// transition, `p / n` and `f / 2 n`). A held slide still comes to its end on its last frame (field), where the disc
    /// stops (Encore's goes on through the transition after it, which it plays before it stops).
    /// M6.1329: at 25 frames a second too, every slide but a held one comes to its end on the frame (field) after its
    /// last one, from the first that shows it (`p / n` and `f / 2 n`; Encore's PAL Blu-ray and DVD, whose transitions
    /// move from their first field: they had been `p / (n - 1)` and `f / (2 n - 1)`, M6.1294).
    /// M6.1338: at 24 frames a second ([`Show::film`]) as Encore's 1080p Blu-ray: every slide comes to its end on its
    /// last frame, and one that a transition brings in is a frame on at the transition's first frame, as the
    /// transition is ([`transition_alpha`]): `(p + 1) / n`, the first slide of the show `p / (n - 1)`.
    fn moment_of_lead(&self, slide: usize, position: u64, field: Option<bool>) -> f32 {
        let shown = self.shown(slide);
        if shown <= 1 {
            return 0.0;
        }
        // Counted in fields on a canvas of fields, else in frames.
        let (per, at) = match field {
            None => (1, position),
            Some(bottom) => (
                2,
                position.saturating_mul(2).saturating_add(u64::from(bottom)),
            ),
        };
        let last = shown.saturating_mul(per).saturating_sub(1);
        // Frame counts of a slide are small; the float holds them exactly.
        if self.film {
            // M6.1338: a frame ahead of the transition that brings it in, at its end on its last frame.
            let ahead = if self.cut(slide).frames() > 0 { per } else { 0 };
            let way = last.saturating_add(ahead).max(1);
            return (at.saturating_add(ahead) as f32 / way as f32).min(1.0);
        }
        let held = self.held.get(slide).copied().unwrap_or(false);
        let to = if held { last } else { last.saturating_add(1) };
        let brought_in = self.late && self.cut(slide).frames() > 0;
        let from = if brought_in { per } else { 0 };
        let way = to.saturating_sub(from).max(1);
        (at.saturating_sub(from) as f32 / way as f32).min(1.0)
    }
}

/// M6.1294: a slide's picture for a frame: on a canvas of two fields, a moving slide's two, each at its field's moment
/// ([`Show::moment_of_lead`]).
struct Fields<'a> {
    /// The whole frame's picture, or the top field's (M6.1313: the first field's, the bottom one on a canvas whose
    /// bottom field comes first, [`Canvas::bottom_first`]).
    top: std::borrow::Cow<'a, [u8]>,
    /// The bottom field's (the second's), where it is another.
    bottom: Option<std::borrow::Cow<'a, [u8]>>,
}

impl Fields<'_> {
    fn top(&self) -> &[u8] {
        &self.top
    }

    fn bottom(&self) -> &[u8] {
        self.bottom.as_deref().unwrap_or(&self.top)
    }
}

/// M6.1294: `slide`'s picture `lead` frames from the first one of `show` that shows the slide `index`; on a canvas of
/// two fields, a moving one at each field's moment.
fn slide_fields<'a>(
    slide: &'a OpenSlide,
    show: &Show<'_>,
    (index, lead): (usize, u64),
    canvas: Canvas,
) -> Result<Fields<'a>, TranscodeError> {
    if canvas.fields && slide.moves() {
        let top = slide.drawn(show.moment_of_lead(index, lead, Some(false)), canvas)?;
        let bottom = slide.drawn(show.moment_of_lead(index, lead, Some(true)), canvas)?;
        return Ok(Fields {
            top,
            bottom: Some(bottom),
        });
    }
    Ok(Fields {
        top: slide.drawn(show.moment_of_lead(index, lead, None), canvas)?,
        bottom: None,
    })
}

/// M6.1294: a frame of two fields (RGB, `width` pixels a line): `top`'s even lines, `bottom`'s odd ones. M6.1313: `top`
/// is the first field's picture and `bottom` the second's: with the bottom field first (`bottom_first`), `bottom`'s are
/// the even lines and `top`'s the odd ones.
fn weave(mut top: Vec<u8>, bottom: &[u8], (width, bottom_first): (usize, bool)) -> Vec<u8> {
    let stride = width.saturating_mul(3).max(1);
    let second = usize::from(!bottom_first);
    for (line, (into, from)) in top
        .chunks_mut(stride)
        .zip(bottom.chunks(stride))
        .enumerate()
    {
        if line % 2 == second {
            for (value, new) in into.iter_mut().zip(from) {
                *value = *new;
            }
        }
    }
    top
}

/// A slide ready to be shown.
enum OpenSlide {
    /// The same picture all the time.
    Still(Vec<u8>),
    /// One that pans or zooms.
    Moving(MovingSlide, Motion),
}

impl OpenSlide {
    fn new(slide: &SlideInput, canvas: Canvas) -> Result<Self, TranscodeError> {
        let size = (canvas.width, canvas.height);
        if slide.is_black() {
            let bytes = u64::from(size.0)
                .checked_mul(u64::from(size.1))
                .and_then(|pixels| usize::try_from(pixels.checked_mul(3)?).ok())
                .ok_or_else(|| unsupported("output frame too large"))?;
            return Ok(Self::Still(vec![0; bytes]));
        }
        let picture = slide_picture(&slide.image, size, canvas.target, (slide.fit, slide.opaque))?;
        let moving = slide.motion.filter(|motion| motion.moves());
        if let Some(motion) = moving {
            let at = picture.placement;
            let moving = MovingSlide::new(
                &picture.rgba,
                (picture.width, picture.height),
                (at.x, at.y, at.width, at.height),
                size,
            )
            .ok_or_else(|| unsupported("failed to render slide"))?;
            return Ok(Self::Moving(moving, motion));
        }
        picture.frame(size).map(Self::Still)
    }

    fn moves(&self) -> bool {
        matches!(self, Self::Moving(..))
    }

    /// [`OpenSlide::at`], made where the pictures of `canvas` are.
    fn drawn(&self, t: f32, canvas: Canvas) -> Result<std::borrow::Cow<'_, [u8]>, TranscodeError> {
        if canvas.beside && self.moves() {
            return on_the_pictures_threads(|| self.at(t));
        }
        self.at(t)
    }

    /// The frame that shows it at `t` ([`Show::moment_of_lead`]).
    fn at(&self, t: f32) -> Result<std::borrow::Cow<'_, [u8]>, TranscodeError> {
        match self {
            Self::Still(rgb) => Ok(rgb.into()),
            // M6.1302: a pan goes its share of the frame's whole width, as Encore's on a DVD and an SD Blu-ray (108 of
            // the 720 pixels; M6.1279 had taken the 704 that show the slide).
            Self::Moving(slide, motion) => slide
                .frame(motion.at(t))
                .map(Into::into)
                .ok_or_else(|| unsupported("failed to render slide")),
        }
    }
}

/// A slide's picture and where it goes on the frame.
struct SlidePicture {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    placement: Placement,
}

impl SlidePicture {
    /// The frame (RGB) of `output` pixels with it.
    fn frame(&self, output: (u32, u32)) -> Result<Vec<u8>, TranscodeError> {
        render_rgb(&self.rgba, self.width, self.height, self.placement, output)
            .ok_or_else(|| unsupported("failed to render slide"))
    }
}

/// Whether the picture file `path` can be a slide (M6.867: found out before a build).
///
/// # Errors
///
/// When it cannot be read or decoded.
pub fn slide_decodes(path: &Path) -> Result<(), TranscodeError> {
    let fit = (SlideFit::default(), false);
    slide_picture(path, (720, 480), FOUR_THREE, fit).map(drop)
}

/// M6.1336: the frame a still clip (a picture on a timeline's video track) shows on a DVD's frame of `standard`, 16:9 when
/// `wide`: the picture placed as a slide of `fit` is (and as the build makes it), without its alpha when `opaque`. Its
/// width, height and RGB.
///
/// # Errors
///
/// When the picture cannot be read or placed.
pub fn still_frame(
    path: &Path,
    (standard, wide): (Standard, bool),
    (fit, opaque): (SlideFit, bool),
) -> Result<(u32, u32, Vec<u8>), TranscodeError> {
    let canvas = disc_canvas(standard, wide, false);
    let size = (canvas.width, canvas.height);
    let picture = slide_picture(path, size, canvas.target, (fit, opaque))?;
    Ok((size.0, size.1, picture.frame(size)?))
}

/// M6.1353: the frame a still clip shows in the Monitor and the Project Preview, at `size` pixels of its title's shape (as
/// they show a video's frames): the picture placed as its title's build places it, on a DVD's frame of `standard`, 16:9
/// when `wide` ([`still_frame`]), or on the HD frame of `hd` pixels of a Blu-ray title made in HD; of that frame, the
/// part its pictures fill (the middle [`crate::picture::ACTIVE_WIDTH`] pixels of a DVD's 720,
/// [`crate::picture::PAL_ACTIVE_WIDTH`] on PAL; the whole HD frame). The Monitor showed the DVD's frame of 720 pixels as
/// it is, 3:2 (too narrow on a 16:9 timeline, too wide on a 4:3 one, with the black at its sides), also on an HD title,
/// whose build fills the HD frame.
///
/// # Errors
///
/// When the picture cannot be read or placed.
pub fn still_frame_shown(
    path: &Path,
    (standard, wide, hd): (Standard, bool, Option<(u32, u32)>),
    (fit, opaque): (SlideFit, bool),
    size: (u32, u32),
) -> Result<Vec<u8>, TranscodeError> {
    let (frame, target, (left, across)) = match hd {
        Some((width, height)) => ((width, height), SIXTEEN_NINE, (0, width)),
        None => {
            let canvas = disc_canvas(standard, wide, false);
            let active = match standard {
                Standard::Ntsc => crate::picture::ACTIVE_WIDTH,
                Standard::Pal => crate::picture::PAL_ACTIVE_WIDTH,
            };
            let left = canvas.width.saturating_sub(active) / 2;
            ((canvas.width, canvas.height), canvas.target, (left, active))
        }
    };
    if frame.0 == 0 || frame.1 == 0 || across == 0 || size.0 == 0 || size.1 == 0 {
        return Err(unsupported("no frame to show the still on"));
    }
    let picture = slide_picture(path, frame, target, (fit, opaque))?;
    // Its place on the part shown, that part stretched over `size`.
    let x_scale = f64::from(size.0) / f64::from(across);
    let y_scale = f64::from(size.1) / f64::from(frame.1);
    let place = picture.placement;
    // `as` saturates; places and sizes within a frame.
    let shown = Placement {
        x: ((place.x - i64::from(left)) as f64 * x_scale).round() as i64,
        y: (place.y as f64 * y_scale).round() as i64,
        width: (f64::from(place.width) * x_scale).round().max(1.0) as u32,
        height: (f64::from(place.height) * y_scale).round().max(1.0) as u32,
    };
    render_rgb(&picture.rgba, picture.width, picture.height, shown, size)
        .ok_or_else(|| unsupported("failed to render the still"))
}

/// One slide's picture, to be letterboxed or cropped on a frame of `output` pixels. A vector drawing (SVG) is rendered
/// at the output size so it stays sharp; a PSD is composited by PhotoCraft; other images are decoded as one-frame video.
fn slide_picture(
    path: &Path,
    output: (u32, u32),
    target: Target,
    (fit, opaque): (SlideFit, bool),
) -> Result<SlidePicture, TranscodeError> {
    let (output_width, output_height) = output;
    let still = if disccraft_photo::is_svg(path) {
        // Render generously (twice the frame) and let the letterbox scale it down.
        Some(disccraft_photo::render_svg_fit(
            path,
            output_width.saturating_mul(2),
            output_height.saturating_mul(2),
        ))
    } else if disccraft_photo::is_document(path) {
        Some(disccraft_photo::load_image(path))
    } else {
        None
    };
    let chosen = crate::pixel_aspect::chosen_pixel_aspect(path);
    let large = if still.is_none() {
        large_photo(path, output, target, (fit, chosen))
    } else {
        None
    };
    if let Some(mut picture) = large {
        if opaque {
            make_opaque(&mut picture.rgba);
        }
        return Ok(picture);
    }
    let (width, height, mut rgba, aspect) = match still {
        Some(still) => {
            let image = still.map_err(|error| TranscodeError::Decode(error.to_string()))?;
            // A document's pixels as chosen, else as it says (M6.1282: else square, as Encore takes them); a drawing
            // (rendered at the frame's size) square.
            let aspect = chosen.unwrap_or_else(|| {
                if disccraft_photo::is_svg(path) {
                    (1, 1)
                } else {
                    crate::pixel_aspect::still_own_aspect(path, (1, 1))
                }
            });
            (image.width, image.height, image.rgba, aspect)
        }
        None => {
            // M6.1234: it reads any picture whole, also one too large for that here (a WebP of many megapixels).
            disccraft_photo::refuse_too_large(path)
                .map_err(|error| TranscodeError::Decode(error.to_string()))?;
            let source = Source::open(path)?;
            let frame = source.video_frame(Tick(0))?;
            // A pixel shape the project chose is the frame's already; else the file's, else square (M6.1282: also a
            // DVD-sized still, as Encore takes it).
            let aspect =
                chosen.unwrap_or_else(|| crate::pixel_aspect::still_own_aspect(path, frame.par));
            let pixels = u64::from(frame.width).saturating_mul(u64::from(frame.height));
            if pixels >= disccraft_photo::LARGE_PICTURE {
                crate::media_cache::let_go(path);
            }
            let rgba = crate::colour_table::rgba(&frame);
            (frame.width, frame.height, rgba, aspect)
        }
    };
    if opaque {
        make_opaque(&mut rgba);
    }
    let placement = placement(width, height, aspect, output, target, fit)
        .ok_or_else(|| unsupported("invalid image geometry"))?;
    Ok(SlidePicture {
        rgba,
        width,
        height,
        placement,
    })
}

/// A slide's picture when it is a photo of many megapixels, made smaller while it is read (M6.1046): at least twice as
/// large as it is drawn, and placed as the whole one is. A photo of 200 megapixels was refused (the media reader decodes
/// at most 512 MB), and each one of 48 took 600 MB. `None` for any other picture, and for one that is not scaled.
fn large_photo(
    path: &Path,
    output: (u32, u32),
    target: Target,
    (fit, chosen): (SlideFit, Option<(u32, u32)>),
) -> Option<SlidePicture> {
    if fit == SlideFit::NoScale {
        return None;
    }
    let mut placed = None;
    let picture = disccraft_photo::reduced_picture(
        path,
        disccraft_photo::LARGE_PICTURE,
        |(width, height)| {
            let aspect =
                chosen.unwrap_or_else(|| crate::pixel_aspect::still_own_aspect(path, (1, 1)));
            let place = placement(width, height, aspect, output, target, fit)?;
            placed = Some(place);
            Some((place.width.checked_mul(2)?, place.height.checked_mul(2)?))
        },
    )?;
    Some(SlidePicture {
        width: picture.image.width,
        height: picture.image.height,
        rgba: picture.image.rgba,
        placement: placed?,
    })
}

/// Every pixel of RGBA `rgba` opaque (Interpret Footage ▸ Ignore Alpha Channel).
fn make_opaque(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
}

/// Frames on each side of a cut for `transition` (half its length), 0 for a hard cut.
fn transition_half_frames(transition: Transition, fps: (u64, u64)) -> u64 {
    if transition.kind == SlideTransition::None {
        return 0;
    }
    let seconds = if transition.seconds.is_finite() {
        transition.seconds.clamp(0.0, MAX_TRANSITION_SECONDS)
    } else {
        0.0
    };
    frames_for_seconds(seconds / 2.0, fps).unwrap_or(0)
}

/// For each slide, the frames the transition at the cut before it takes (none for the first slide): the wanted half for
/// that cut on each side of it, cut to half of the shorter neighbour so a transition never swallows a slide. M6.802:
/// after a slide that is `held` both halves come after the cut, at most half of the slide coming in: the disc stops on
/// the held slide's last picture, which had been a mix of the two slides.
fn cut_frames(frame_counts: &[u64], wanted: &[u64], held: &[bool]) -> Vec<CutFrames> {
    let mut cuts = vec![CutFrames::default(); frame_counts.len()];
    for (index, cut) in cuts.iter_mut().enumerate().skip(1) {
        let previous = index.saturating_sub(1);
        let before = frame_counts.get(previous).copied().unwrap_or(0) / 2;
        let after = frame_counts.get(index).copied().unwrap_or(0) / 2;
        let half = wanted.get(index).copied().unwrap_or(0);
        *cut = if held.get(previous).copied().unwrap_or(false) {
            CutFrames {
                before: 0,
                after: half.saturating_mul(2).min(after),
            }
        } else {
            let half = half.min(before).min(after);
            CutFrames {
                before: half,
                after: half,
            }
        };
    }
    cuts
}

/// How far a transition has come at `position` of its `frames` at `fps` frames a second (0 to 1).
///
/// M6.1291: as Encore CS6's discs measured. At a whole rate (a 25 fps PAL DVD) the first frame is still the slide going
/// out and each frame after it moves `1 / frames` (`position / frames`); at the rates of 1001 (29.97 NTSC, and an HD
/// Blu-ray's fields) the first two frames are still the slide going out and the rest move `1 / (frames - 1)`. Both end
/// one step short of the slide coming in, which the frame after the transition shows. Before, every frame moved
/// `1 / (frames + 1)` from the first (one or two frames ahead of Encore's), as a transition too short for those steps
/// still does. M6.1338: at 24 frames a second ([`FILM`]) Encore's 1080p Blu-ray is a frame ahead: `(position + 1) /
/// frames`, the last frame the slide coming in (a Cross Dissolve of 48 frames measured `(j + 1) / 48` to 0.01).
fn transition_alpha(position: u64, frames: u64, fps: (u64, u64)) -> f32 {
    let (held, steps) = if fps.1 == 1001 {
        (1, frames.saturating_sub(1))
    } else {
        (0, frames)
    };
    // M6.1338: at 24 frames a second a frame ahead: the first frame has moved a step, the last shows the slide coming in.
    let ahead = u64::from(fps == FILM);
    // Small integers: exact in f32.
    let share = if steps < 2 {
        position.saturating_add(1) as f32 / frames.saturating_add(1) as f32
    } else {
        position.saturating_sub(held).saturating_add(ahead) as f32 / steps as f32
    };
    share.clamp(0.0, 1.0)
}

/// M6.1292: [`transition_alpha`] of a field of a frame shown as two fields, the top one first (an HD Blu-ray's 1080i):
/// the top field's is the frame's, the bottom field's half a frame later, half way to the next frame's. Encore's HD
/// Blu-ray draws its transitions so, field by field (at 29.97 frames a second, field `f` from 0 of the transition's
/// `n` frames `(f - 2) / (2n - 2)` of the way through). M6.1313: `bottom` is the second field in time, the top one on
/// an NTSC SD Blu-ray, whose bottom field comes first ([`Canvas::bottom_first`]).
fn field_alpha(position: u64, frames: u64, fps: (u64, u64), bottom: bool) -> f32 {
    let top = transition_alpha(position, frames, fps);
    if bottom {
        (top + transition_alpha(position.saturating_add(1), frames, fps)) / 2.0
    } else {
        top
    }
}

/// One frame of the transition `cut` from `from` to `to` (RGB, of `canvas`' size) at `position` of its `frames`. M6.1292:
/// on a canvas of two fields, as Encore's HD Blu-ray, each field drawn at its own moment ([`field_alpha`]) with its
/// border's band and soft edges in the field's lines ([`crate::transitions::raster`]), and the two woven together.
/// M6.1294: the slides' pictures for the top field (or the whole frame) and for the bottom one, another where a slide
/// pans or zooms ([`slide_fields`]).
fn cut_frame(
    cut: Transition,
    ((from, to), later): Pictures<'_>,
    (position, frames): (u64, u64),
    canvas: Canvas,
) -> Vec<u8> {
    let size = (
        usize::try_from(canvas.width).unwrap_or(0),
        usize::try_from(canvas.height).unwrap_or(0),
    );
    let look = crate::transitions::Look {
        kind: cut.kind,
        options: cut.options,
        pixel: canvas.pixel(),
        raster: crate::transitions::raster(canvas.fields),
    };
    if !canvas.fields {
        let alpha = transition_alpha(position, frames, canvas.fps);
        return transition_frame(look, from, to, alpha, size);
    }
    let [top, bottom] =
        [false, true].map(|is_bottom| field_alpha(position, frames, canvas.fps, is_bottom));
    let woven = transition_frame(look, from, to, top, size);
    // M6.1294: the bottom field of a moving slide at its own moment too.
    if bottom == top && later.is_none() {
        return woven;
    }
    let (from, to) = later.unwrap_or((from, to));
    let second = transition_frame(look, from, to, bottom, size);
    weave(woven, &second, (size.0, canvas.bottom_first))
}

/// M6.1294: the two slides' pictures at a cut, `(from, to)`, for the whole frame or its top field, and for its bottom
/// field where one of them is another ([`slide_fields`]).
type Pictures<'a> = ((&'a [u8], &'a [u8]), Option<(&'a [u8], &'a [u8])>);

/// One frame of a transition from `from` to `to` (RGB, `size` pixels), `alpha` of the way through.
fn transition_frame(
    look: crate::transitions::Look,
    from: &[u8],
    to: &[u8],
    alpha: f32,
    (width, height): (usize, usize),
) -> Vec<u8> {
    match look.kind {
        SlideTransition::None => to.to_vec(),
        SlideTransition::CrossDissolve => blend_rgb(from, to, alpha),
        SlideTransition::DipToBlack => {
            let black = vec![0_u8; from.len()];
            if alpha < 0.5 {
                blend_rgb(from, &black, alpha * 2.0)
            } else {
                blend_rgb(&black, to, (alpha - 0.5) * 2.0)
            }
        }
        // At Encore's first settings (M6.1286: with its options, as Encore's other ones).
        SlideTransition::Wipe if look.options == crate::transitions::Options::FIRST => {
            let stride = width.saturating_mul(3).max(1);
            // `as` saturates; the edge is a column count.
            let edge = ((width as f32 * alpha).round() as usize)
                .min(width)
                .saturating_mul(3);
            // M6.1430: each row the slide coming in up to the edge.
            let mut out = from.to_vec();
            for (row, to) in out.chunks_mut(stride).zip(to.chunks(stride)) {
                for (new, to) in row.iter_mut().zip(to).take(edge) {
                    *new = *to;
                }
            }
            out
        }
        // M6.1283: Encore's other thirteen.
        _ => crate::transitions::frame(look, from, to, alpha, (width, height)),
    }
}

/// `from` and `to` mixed, `alpha` of `to`. M6.1430: a part of it on each thread of the caller's pool.
fn blend_rgb(from: &[u8], to: &[u8], alpha: f32) -> Vec<u8> {
    /// The bytes one thread mixes at a time.
    const PART: usize = 64 * 1024;
    let alpha = alpha.clamp(0.0, 1.0);
    let rest = 1.0 - alpha;
    let mut out = vec![0_u8; from.len().min(to.len())];
    out.par_chunks_mut(PART)
        .zip(from.par_chunks(PART))
        .zip(to.par_chunks(PART))
        .for_each(|((out, from), to)| {
            for ((new, a), b) in out.iter_mut().zip(from).zip(to) {
                let mixed = f32::from(*a) * rest + f32::from(*b) * alpha;
                // M6.925: 0..=255, rounded (a half up) without a call for every sample; `as` saturates.
                let whole = mixed as i32;
                *new = (whole + i32::from(mixed - whole as f32 >= 0.5)) as u8;
            }
        });
    out
}

fn write_slideshow_audio(
    audio: &[PathBuf],
    loop_audio: bool,
    audio_out: &Path,
    total_seconds: f64,
) -> Result<(), TranscodeError> {
    let sample_frames = crate::audio::sample_frames_from_seconds(total_seconds)
        .ok_or_else(|| unsupported("audio duration out of range"))?;
    if audio.is_empty() {
        let frames_usize = usize::try_from(sample_frames)
            .map_err(|_| TranscodeError::Unsupported("slideshow too long".to_string()))?;
        write_silent_wav(audio_out, frames_usize)?;
        return Ok(());
    }
    let _ = crate::audio::write_audio_sequence(audio, sample_frames, loop_audio, audio_out)?;
    Ok(())
}

fn frames_for_seconds(seconds: f64, fps: (u64, u64)) -> Option<u64> {
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }

    let (fps_num, fps_den) = fps;
    let value = seconds * fps_num as f64 / fps_den as f64;

    if !value.is_finite() || value < 0.0 {
        return None;
    }

    let rounded = value.round();
    if rounded > u64::MAX as f64 {
        return None;
    }

    Some(rounded as u64)
}

fn fps(standard: Standard) -> (u64, u64) {
    if standard == Standard::Ntsc {
        (30_000, 1_001)
    } else {
        (25, 1)
    }
}

fn output_height(standard: Standard) -> u32 {
    if standard == Standard::Ntsc { 480 } else { 576 }
}

fn report_progress(progress: &mut dyn FnMut(f32), done: u64, total: u64) {
    let fraction = if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64) as f32
    };

    progress(fraction.clamp(0.0, 1.0));
}

fn unsupported(message: &str) -> TranscodeError {
    TranscodeError::Unsupported(message.to_string())
}

/// Where a `source_width` x `source_height` picture (pixel aspect `par`) goes for `fit` on an `output` frame
/// shown at the shape `target`.
fn placement(
    source_width: u32,
    source_height: u32,
    par: (u32, u32),
    output: (u32, u32),
    target: Target,
    fit: SlideFit,
) -> Option<Placement> {
    let (output_width, output_height) = output;
    if source_width == 0 || source_height == 0 || output_height == 0 || output_width == 0 {
        return None;
    }
    match fit {
        SlideFit::ScaleAndMatte => {
            let geometry = target_geometry(source_width, source_height, par, output, target)?;
            Some(Placement {
                x: i64::from(geometry.x),
                y: i64::from(geometry.y),
                width: geometry.width,
                height: geometry.height,
            })
        }
        SlideFit::ScaleAndCrop => {
            let par_num = if par.0 == 0 { 1 } else { par.0 };
            let par_den = if par.1 == 0 { 1 } else { par.1 };
            let aspect_num = u128::from(source_width).checked_mul(u128::from(par_num))?;
            let aspect_den = u128::from(source_height).checked_mul(u128::from(par_den))?;
            let left = aspect_num.checked_mul(target.den)?;
            let right = target.num.checked_mul(aspect_den)?;
            if left == 0 || right == 0 {
                return None;
            }
            // Wider than the frame: as tall as the frame and wider; taller: as wide and taller.
            let (width, height) = if left >= right {
                let width = u128::from(output_width).checked_mul(left)? / right;
                (
                    clamp_u128(width, output_width.saturating_mul(64)),
                    output_height,
                )
            } else {
                let height = u128::from(output_height).checked_mul(right)? / left;
                (
                    output_width,
                    clamp_u128(height, output_height.saturating_mul(64)),
                )
            };
            Some(Placement {
                x: (i64::from(output_width) - i64::from(width)) / 2,
                y: (i64::from(output_height) - i64::from(height)) / 2,
                width: width.max(1),
                height: height.max(1),
            })
        }
        SlideFit::NoScale => Some(Placement {
            x: (i64::from(output_width) - i64::from(source_width)) / 2,
            y: (i64::from(output_height) - i64::from(source_height)) / 2,
            width: source_width,
            height: source_height,
        }),
    }
}

fn target_geometry(
    source_width: u32,
    source_height: u32,
    par: (u32, u32),
    output: (u32, u32),
    target: Target,
) -> Option<Geometry> {
    let (output_width, output_height) = output;
    if source_width == 0 || source_height == 0 || output_height == 0 {
        return None;
    }

    let par_num = if par.0 == 0 { 1 } else { par.0 };
    let par_den = if par.1 == 0 { 1 } else { par.1 };

    let aspect_num = u128::from(source_width).checked_mul(u128::from(par_num))?;
    let aspect_den = u128::from(source_height).checked_mul(u128::from(par_den))?;
    if aspect_num == 0 || aspect_den == 0 {
        return None;
    }

    let left = aspect_num.checked_mul(target.den)?;
    let right = target.num.checked_mul(aspect_den)?;

    // M6.1279: a still the frame's size fills it as it is, as a video does (M6.644): a 720 x 480 one of 8:9 pixels is
    // the 4:3 picture in all 720 of them, not in the middle 704.
    let own =
        crate::picture::is_the_frames_own((source_width, source_height), output, (left, right))?;
    let (width, height) = if left == right || own {
        (output_width, output_height)
    } else if left > right {
        let height = scaled_height(output_height, aspect_num, aspect_den, target)?;
        (output_width, height)
    } else {
        let width = scaled_width(output_width, aspect_num, aspect_den, target)?;
        (width, output_height)
    };

    let width = width.clamp(1, output_width.max(1));
    let height = height.clamp(1, output_height.max(1));
    let x = output_width.saturating_sub(width) / 2;
    let y = output_height.saturating_sub(height) / 2;

    Some(Geometry {
        x,
        y,
        width,
        height,
    })
}

fn scaled_height(
    output_height: u32,
    aspect_num: u128,
    aspect_den: u128,
    target: Target,
) -> Option<u32> {
    let numerator = u128::from(output_height)
        .checked_mul(target.num)?
        .checked_mul(aspect_den)?;
    let denominator = target.den.checked_mul(aspect_num)?;
    if denominator == 0 {
        return Some(output_height);
    }

    Some(clamp_u128(numerator / denominator, output_height))
}

/// The width of a picture as tall as the frame: its share of the frame's width is its shape over the frame's
/// shown shape (`target`), whatever the frame's pixels are.
fn scaled_width(
    output_width: u32,
    aspect_num: u128,
    aspect_den: u128,
    target: Target,
) -> Option<u32> {
    let numerator = u128::from(output_width)
        .checked_mul(aspect_num)?
        .checked_mul(target.den)?;
    let denominator = aspect_den.checked_mul(target.num)?;
    if denominator == 0 {
        return Some(output_width);
    }

    Some(clamp_u128(numerator / denominator, output_width))
}

fn clamp_u128(value: u128, max: u32) -> u32 {
    if value > u128::from(max) {
        max
    } else {
        u32::try_from(value).unwrap_or(max)
    }
}

/// Draws the picture into a black frame of `output` at `placement`, cut to the frame: the HD transcode's scaler
/// (the columns' and rows' positions worked out once, the rows shared between the cores; M6.365).
fn render_rgb(
    rgba: &[u8],
    source_width: u32,
    source_height: u32,
    placement: Placement,
    output: (u32, u32),
) -> Option<Vec<u8>> {
    render_rgb_filtered(rgba, (source_width, source_height), placement, output).or_else(|| {
        crate::hd::render_rgb_placed(
            rgba,
            (source_width, source_height),
            (placement.x, placement.y, placement.width, placement.height),
            output,
        )
    })
}

/// The most samples a slide is scaled to before it is cut to the frame: four frames' worth (a picture filling a
/// frame of another shape reaches past it by far less).
const MOST_SCALED_FRAMES: u64 = 4;

/// M6.650: a slide scaled with the filtered scaler (a photo made smaller averaged over the pixels each new one
/// covers, made larger by the Lanczos kernel), not sampled two by two: a 4000-pixel photo on a DVD is made more
/// than five times smaller, and its fine detail shimmered as aliasing. A placement reaching past the frame is
/// scaled whole and cut. `None` (the two-by-two sampling then) when the placement is too large.
fn render_rgb_filtered(
    rgba: &[u8],
    source: (u32, u32),
    placement: Placement,
    (output_width, output_height): (u32, u32),
) -> Option<Vec<u8>> {
    let (x, y) = (placement.x, placement.y);
    let (width, height) = (placement.width, placement.height);
    let inside = x >= 0
        && y >= 0
        && x.checked_add(i64::from(width))? <= i64::from(output_width)
        && y.checked_add(i64::from(height))? <= i64::from(output_height);
    if inside {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        return crate::resample::render_rgb_filtered(
            rgba,
            source,
            (x, y, width, height),
            (output_width, output_height),
        );
    }
    let frame = u64::from(output_width).checked_mul(u64::from(output_height))?;
    if u64::from(width).checked_mul(u64::from(height))? > frame.checked_mul(MOST_SCALED_FRAMES)? {
        return None;
    }
    let whole =
        crate::resample::render_rgb_filtered(rgba, source, (0, 0, width, height), (width, height))?;
    let (ow, oh) = (
        usize::try_from(output_width).ok()?,
        usize::try_from(output_height).ok()?,
    );
    let mut rgb = vec![0u8; ow.checked_mul(oh)?.checked_mul(3)?];
    let pw = usize::try_from(width).ok()?;
    let left_at = usize::try_from(x.max(0)).ok()?;
    let (left, top) = (x.max(0), y.max(0));
    let right = x
        .checked_add(i64::from(width))?
        .min(i64::from(output_width));
    let bottom = y
        .checked_add(i64::from(height))?
        .min(i64::from(output_height));
    if left >= right || top >= bottom {
        return Some(rgb);
    }
    let columns = usize::try_from(right - left).ok()?;
    let from_x = usize::try_from(left - x).ok()?;
    for row in top..bottom {
        let from_y = usize::try_from(row - y).ok()?;
        let to_y = usize::try_from(row).ok()?;
        let from = (from_y.checked_mul(pw)?.checked_add(from_x)?).checked_mul(3)?;
        let to = to_y.checked_mul(ow)?.checked_add(left_at)?.checked_mul(3)?;
        let line = whole.get(from..from.checked_add(columns * 3)?)?;
        rgb.get_mut(to..to.checked_add(columns * 3)?)?
            .copy_from_slice(line);
    }
    Some(rgb)
}

/// [`render_rgb`] a pixel at a time, as it was before M6.365: what its result is checked against.
#[cfg(test)]
fn render_rgb_one_by_one(
    rgba: &[u8],
    source_width: u32,
    source_height: u32,
    placement: Placement,
    output: (u32, u32),
) -> Option<Vec<u8>> {
    let (output_width, output_height) = output;
    let width_px = output_width as usize;
    let height = output_height as usize;
    let size = width_px.checked_mul(height)?.checked_mul(3)?;
    let mut rgb = vec![0u8; size];

    let start_x = placement.x.max(0);
    let start_y = placement.y.max(0);
    let end_x = placement
        .x
        .checked_add(i64::from(placement.width))?
        .min(i64::from(output_width));
    let end_y = placement
        .y
        .checked_add(i64::from(placement.height))?
        .min(i64::from(output_height));

    for y in start_y..end_y {
        for x in start_x..end_x {
            // Inside the frame and the placement, so these fit.
            let offset_x = u32::try_from(x.saturating_sub(placement.x)).ok()?;
            let offset_y = u32::try_from(y.saturating_sub(placement.y)).ok()?;
            let sx = crate::hd::source_coordinate(offset_x, 0, placement.width, source_width);
            let sy = crate::hd::source_coordinate(offset_y, 0, placement.height, source_height);
            let pixel = crate::hd::sample_bilinear(rgba, source_width, source_height, sx, sy)?;
            write_rgb(
                &mut rgb,
                width_px,
                u32::try_from(y).ok()?,
                u32::try_from(x).ok()?,
                pixel,
            )?;
        }
    }

    Some(rgb)
}

#[cfg(test)]
fn write_rgb(rgb: &mut [u8], output_width: usize, y: u32, x: u32, pixel: [u8; 3]) -> Option<()> {
    let row = usize::try_from(y).ok()?.checked_mul(output_width)?;
    let col = usize::try_from(x).ok()?;
    let index = row.checked_add(col)?.checked_mul(3)?;
    let end = index.checked_add(3)?;
    let slot = rgb.get_mut(index..end)?;
    slot.copy_from_slice(&pixel);
    Some(())
}

fn write_silent_wav(path: &Path, sample_frames: usize) -> Result<(), TranscodeError> {
    let channels: u16 = 2;
    let bits: u16 = 16;

    let block_align = channels
        .checked_mul(bits / 8)
        .ok_or_else(|| unsupported("WAV block align overflow"))?;
    let byte_rate = audio::SAMPLE_RATE
        .checked_mul(u32::from(block_align))
        .ok_or_else(|| unsupported("WAV byte rate overflow"))?;

    let data_size = sample_frames
        .checked_mul(usize::from(block_align))
        .ok_or_else(|| unsupported("WAV data size overflow"))?;
    let data_size_u32 =
        u32::try_from(data_size).map_err(|_| unsupported("WAV data size too large"))?;
    let file_size = data_size_u32
        .checked_add(36)
        .ok_or_else(|| unsupported("WAV file size too large"))?;

    let file = File::create(path).map_err(|error| io_error(path, error))?;
    let mut writer = BufWriter::new(file);

    writer
        .write_all(b"RIFF")
        .map_err(|error| io_error(path, error))?;
    write_u32_le(path, &mut writer, file_size)?;
    writer
        .write_all(b"WAVE")
        .map_err(|error| io_error(path, error))?;
    writer
        .write_all(b"fmt ")
        .map_err(|error| io_error(path, error))?;
    write_u32_le(path, &mut writer, 16)?;
    write_u16_le(path, &mut writer, 1)?;
    write_u16_le(path, &mut writer, channels)?;
    write_u32_le(path, &mut writer, audio::SAMPLE_RATE)?;
    write_u32_le(path, &mut writer, byte_rate)?;
    write_u16_le(path, &mut writer, block_align)?;
    write_u16_le(path, &mut writer, bits)?;
    writer
        .write_all(b"data")
        .map_err(|error| io_error(path, error))?;
    write_u32_le(path, &mut writer, data_size_u32)?;

    let zeros = [0u8; 8192];
    let mut remaining = data_size;

    while remaining > 0 {
        let n = remaining.min(zeros.len());
        let chunk = zeros
            .get(..n)
            .ok_or_else(|| unsupported("zero chunk out of range"))?;
        writer
            .write_all(chunk)
            .map_err(|error| io_error(path, error))?;
        remaining -= n;
    }

    writer.flush().map_err(|error| io_error(path, error))?;
    Ok(())
}

fn write_u32_le<W: Write>(path: &Path, writer: &mut W, value: u32) -> Result<(), TranscodeError> {
    writer
        .write_all(&value.to_le_bytes())
        .map_err(|error| io_error(path, error))
}

fn write_u16_le<W: Write>(path: &Path, writer: &mut W, value: u16) -> Result<(), TranscodeError> {
    writer
        .write_all(&value.to_le_bytes())
        .map_err(|error| io_error(path, error))
}

#[cfg(test)]
mod tests {
    use super::{FOUR_THREE, Placement, SIXTEEN_NINE, SlideFit, placement, slide_picture};

    /// An RGB PNG at `path` of `size` pixels, `pixel` giving each one's bytes: all of them.
    #[allow(clippy::unwrap_used)]
    fn png(
        path: &std::path::Path,
        size: (u32, u32),
        pixel: impl Fn(u32, u32) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut data = Vec::new();
        for y in 0..size.1 {
            for x in 0..size.0 {
                data.extend(pixel(x, y));
            }
        }
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut encoder = png::Encoder::new(file, size.0, size.1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        data
    }

    /// M6.1046: a photo of many megapixels, made smaller while it is read, is placed as the whole one is and drawn with
    /// its detail, in every fit and as a still and a moving slide's picture; one shown pixel for pixel is read whole.
    #[test]
    fn a_large_photo_is_drawn_as_the_whole_one() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("slide-large-photo").unwrap();
        for (name, size) in [("wide.png", (6400u32, 3900u32)), ("tall.png", (3900, 6400))] {
            let path = dir.join(name);
            // Rings growing finer to the outside (down to 5 of a frame's pixels), over a slope.
            let rgb = png(&path, size, |x, y| {
                let (x, y) = (f64::from(x) - 3000.0, f64::from(y) - 2000.0);
                let ring = (x.mul_add(x, y * y) / 60_000.0).sin() * 60.0;
                let level = |slope: f64| (128.0 + ring + slope).clamp(0.0, 255.0) as u8;
                vec![level(x / 80.0), level(y / 80.0), level(-x / 80.0)]
            });
            let pixels = rgb.as_chunks::<3>().0.iter();
            let whole: Vec<u8> = pixels.flat_map(|&[r, g, b]| [r, g, b, 255]).collect();
            for (output, target) in [((720, 480), FOUR_THREE), ((1920, 1080), SIXTEEN_NINE)] {
                for fit in [SlideFit::ScaleAndMatte, SlideFit::ScaleAndCrop] {
                    let slide = slide_picture(&path, output, target, (fit, false)).unwrap();
                    let place = placement(size.0, size.1, (1, 1), output, target, fit).unwrap();
                    assert_eq!(slide.placement, place);
                    let least = |side: u32, whole: u32| (side * 2).min(whole);
                    assert!(slide.width >= least(place.width, size.0));
                    assert!(slide.height >= least(place.height, size.1));
                    if output.0 == 720 {
                        assert!(slide.width <= size.0 / 2, "{}", slide.width);
                    }
                    let drawn = slide.frame(output).unwrap();
                    let expected = super::render_rgb(&whole, size.0, size.1, place, output);
                    let expected = expected.unwrap();
                    let squares: u64 = drawn
                        .iter()
                        .zip(&expected)
                        .map(|(a, b)| u64::from(a.abs_diff(*b)).pow(2))
                        .sum();
                    let mean = squares as f64 / drawn.len() as f64;
                    let psnr = 10.0 * (255.0 * 255.0 / mean.max(1e-6)).log10();
                    assert!(psnr > 40.0, "{name} {output:?} {fit:?}: {psnr:.1} dB");
                }
            }
            let fit = (SlideFit::NoScale, false);
            let slide = slide_picture(&path, (720, 480), FOUR_THREE, fit).unwrap();
            assert_eq!((slide.width, slide.height), size);
        }
    }

    /// M6.1234: a WebP of more than 80 megapixels, which the photos' reader refuses (it is read whole, at up to ten bytes
    /// a pixel), is not given to the media reader either, which reads it whole (one of 100 megapixels took 770 MB there).
    /// One of 48 is not refused.
    #[test]
    fn a_webp_too_large_to_read_is_no_slide() {
        #![allow(clippy::unwrap_used)]
        let dir = disccraft_test_support::TempDir::new("slide-huge-webp").unwrap();
        // A lossless one's header (RFC 9649 3.2: the signature, the width and the height less one in 14 bits each).
        let webp = |width: u32, height: u32| {
            let bits = (width - 1) | (height - 1) << 14;
            let body = [&[0x2f][..], &bits.to_le_bytes(), &[0; 8]].concat();
            let length = u32::try_from(body.len()).unwrap();
            let chunk = [&b"VP8L"[..], &length.to_le_bytes(), &body].concat();
            let size = u32::try_from(4 + chunk.len()).unwrap();
            [&b"RIFF"[..], &size.to_le_bytes(), b"WEBP", &chunk].concat()
        };
        let path = dir.join("huge.webp");
        std::fs::write(&path, webp(10_000, 10_000)).unwrap();
        let error = super::slide_decodes(&path).unwrap_err().to_string();
        assert!(
            error.contains("10000 x 10000 pixels is too large") && error.contains("80 megapixels"),
            "{error}"
        );
        // (Damaged, but not refused for its size.)
        std::fs::write(&path, webp(8_000, 6_000)).unwrap();
        let error = super::slide_decodes(&path).unwrap_err().to_string();
        assert!(!error.contains("too large"), "{error}");
    }

    /// M6.1046: a photo that takes more than 512 MB decoded (179 megapixels, 134 with an alpha channel), which the media
    /// reader refuses, is a slide.
    #[test]
    fn a_photo_of_140_megapixels_is_a_slide() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use std::io::Write as _;
        let dir = disccraft_test_support::TempDir::new("slide-huge-photo").unwrap();
        let path = dir.join("huge.png");
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, 14_000, 10_000);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().unwrap();
        let mut rows = writer.stream_writer().unwrap();
        let half = |level: u8| [level, level, level, 255].repeat(7000);
        let row = [half(60), half(190)].concat();
        for _ in 0..10_000 {
            rows.write_all(&row).unwrap();
        }
        rows.finish().unwrap();
        writer.finish().unwrap();
        let fit = (SlideFit::ScaleAndMatte, false);
        let slide = slide_picture(&path, (720, 480), FOUR_THREE, fit).unwrap();
        let frame = slide.frame((720, 480)).unwrap();
        let middle = &frame[240 * 720 * 3..][..720 * 3];
        assert_eq!((middle[100 * 3], middle[600 * 3]), (60, 190));
        // And wherever else a picture is shown, as a title's still.
        let (_, _, rgb) = crate::first_frame(&path).unwrap();
        let middle = &rgb[240 * 720 * 3..][..720 * 3];
        assert_eq!((middle[100 * 3], middle[600 * 3]), (60, 190));
    }

    /// M6.365: the two-by-two scaler gives, byte for byte, what the pixel-at-a-time one gave: inside the frame,
    /// reaching past each edge (pan and zoom), enlarged and reduced, with see-through pixels, and wholly outside.
    /// (M6.650: the slideshow scales with the filtered scaler; this one is what is left when a placement is too
    /// large for it.)
    #[test]
    fn the_slide_scaler_gives_the_pixel_at_a_time_bytes() {
        let (sw, sh) = (37u32, 23u32);
        let mut seed = 77u32;
        let rgba: Vec<u8> = (0..sw * sh * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8
            })
            .collect();
        let opaque: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b, 255])
            .collect();
        for picture in [&opaque, &rgba] {
            for (x, y, width, height) in [
                (10, 8, 700, 460),
                (-40, -30, 800, 540),
                (300, 200, 1000, 900),
                (-500, 100, 600, 50),
                (0, 0, 1, 1),
                (720, 0, 20, 20),
                (-10, -10, 5, 5),
                (5, 3, 20, 11),
            ] {
                let placement = Placement {
                    x,
                    y,
                    width,
                    height,
                };
                assert_eq!(
                    crate::hd::render_rgb_placed(
                        picture,
                        (sw, sh),
                        (x, y, width, height),
                        (720, 480)
                    ),
                    super::render_rgb_one_by_one(picture, sw, sh, placement, (720, 480)),
                    "{x} {y} {width} {height}"
                );
            }
        }
    }

    /// M6.650: a slide is scaled with the filtered scaler: a fine checkerboard photo made smaller averages to grey
    /// (sampled two by two it showed a pattern), inside the frame and reaching past it (cut to the frame, black
    /// around a letterboxed one); a placement too large for it falls back to the two-by-two scaler.
    #[test]
    #[allow(clippy::indexing_slicing)]
    fn a_slide_is_scaled_with_the_filter() {
        let (sw, sh) = (2000u32, 1500u32);
        let rgba: Vec<u8> = (0..sh)
            .flat_map(|y| {
                (0..sw).flat_map(move |x| {
                    let value = if (x + y) % 2 == 0 { 255 } else { 0 };
                    [value, value, value, 255]
                })
            })
            .collect();
        let range = |rgb: &[u8]| {
            rgb.iter()
                .fold((255u8, 0u8), |(low, high), v| (low.min(*v), high.max(*v)))
        };
        // Letterboxed inside the frame.
        let fit = Placement {
            x: 40,
            y: 0,
            width: 640,
            height: 480,
        };
        let rgb = super::render_rgb(&rgba, sw, sh, fit, (720, 480)).unwrap();
        let picture: Vec<u8> = rgb
            .chunks(720 * 3)
            .flat_map(|row| row[40 * 3..680 * 3].to_vec())
            .collect();
        let (low, high) = range(&picture);
        assert!(low >= 100 && high <= 155, "{low}..{high}");
        assert_eq!(&rgb[..3], [0, 0, 0]);
        let bilinear =
            crate::hd::render_rgb_placed(&rgba, (sw, sh), (40, 0, 640, 480), (720, 480)).unwrap();
        let (low, high) = range(&bilinear[40 * 3..680 * 3]);
        assert!(high - low > 150, "{low}..{high}");
        // Filling the frame, reaching past its top and bottom: cut, every pixel grey.
        let fill = Placement {
            x: 0,
            y: -30,
            width: 720,
            height: 540,
        };
        let rgb = super::render_rgb(&rgba, sw, sh, fill, (720, 480)).unwrap();
        assert_eq!(rgb.len(), 720 * 480 * 3);
        let (low, high) = range(&rgb);
        assert!(low >= 100 && high <= 155, "{low}..{high}");
        // Far larger than the frame: the two-by-two scaler.
        let huge = Placement {
            x: -2000,
            y: -2000,
            width: 6000,
            height: 4500,
        };
        assert_eq!(
            super::render_rgb(&rgba, sw, sh, huge, (720, 480)),
            crate::hd::render_rgb_placed(&rgba, (sw, sh), (-2000, -2000, 6000, 4500), (720, 480))
        );
    }

    /// M6.294: a slide whose alpha channel is ignored keeps its colours, every pixel opaque.
    #[test]
    fn an_ignored_alpha_channel_is_opaque() {
        let mut rgba = vec![200, 100, 50, 128, 10, 20, 30, 0];
        super::make_opaque(&mut rgba);
        assert_eq!(rgba, vec![200, 100, 50, 255, 10, 20, 30, 255]);
    }
    use super::{
        SlideTransition, Transition, cut_frames, transition_alpha, transition_frame,
        transition_half_frames,
    };
    use std::error::Error;

    /// A wide (2:1) vector slide is rendered sharp and letterboxed into the 4:3 frame.
    /// A zoom in starts with the picture as it is and ends enlarged about its centre; a pan without zoom keeps the
    /// enlarged size and travels from one side to the other; no motion leaves the picture alone.
    #[test]
    fn pan_and_zoom_move_the_picture() {
        use super::{Motion, MovingSlide};
        // A 16 x 8 frame, black with one white column at x = 12.
        let rgba: Vec<u8> = (0..16 * 8)
            .flat_map(|at| {
                let level = if at % 16 == 12 { 255 } else { 0 };
                [level, level, level, 255]
            })
            .collect();
        let rgb: Vec<u8> = (0..16 * 8 * 4)
            .filter(|at| at % 4 != 3)
            .filter_map(|at| rgba.get(at).copied())
            .collect();
        let slide = MovingSlide::new(&rgba, (16, 8), (0, 0, 16, 8), (16, 8));
        let frame = |motion: Motion, t: f32| {
            slide
                .as_ref()
                .and_then(|slide| slide.frame(motion.at(t)))
                .unwrap_or_default()
        };
        // The x of the brightest pixel in the middle row.
        let bright = |frame: &[u8]| -> usize {
            (0..16)
                .max_by_key(|x| frame.get((4 * 16 + x) * 3).copied().unwrap_or(0))
                .unwrap_or(0)
        };
        let zoom_in = Motion {
            from: (0, 0),
            to: (0, 0),
            zoom: 1,
        };
        assert_eq!(frame(zoom_in, 0.0), rgb);
        // Enlarged about the centre (x = 8): the column moves outwards.
        assert!(bright(&frame(zoom_in, 1.0)) >= 12);
        assert_eq!(zoom_in.at(0.0).0, 1.0);
        assert!((zoom_in.at(1.0).0 - super::MOTION_SCALE).abs() < 1e-6);
        let zoom_out = Motion {
            from: (0, 0),
            to: (0, 0),
            zoom: -1,
        };
        assert_eq!(frame(zoom_out, 1.0), rgb);

        // The picture moving left: the view's centre goes from left of the middle to right of it.
        let left = Motion {
            from: (-1, 0),
            to: (1, 0),
            zoom: 0,
        };
        let (scale, first, _) = left.at(0.0);
        let (_, last, _) = left.at(1.0);
        assert!((scale - super::MOTION_SCALE).abs() < 1e-6);
        assert!(first < 0.0 && last > 0.0 && (first + last).abs() < 1e-6);
        let right = Motion {
            from: (1, 0),
            to: (-1, 0),
            zoom: 0,
        };
        assert!(right.at(0.0).1 > 0.0 && right.at(1.0).1 < 0.0);
        let up = Motion {
            from: (0, -1),
            to: (0, 1),
            zoom: 0,
        };
        assert!(up.at(0.0).2 < 0.0 && up.at(1.0).2 > 0.0 && up.at(0.5).1 == 0.0);

        let still = Motion {
            from: (0, 0),
            to: (0, 0),
            zoom: 0,
        };
        assert_eq!(frame(still, 0.7), rgb);
    }

    /// M6.1279: on a 4:3 DVD a 4:3 slide lies in the middle 704 of the frame's 720 pixels (x 8 to 712), as Encore's did,
    /// a 16:9 one is 368 lines high and a 720 x 480 one of the frame's own pixels fills it. M6.1302: a pan or zoom has
    /// the room of the frame's whole width, as Encore's (its pans go 108 of the 720 pixels, not 105.6 of the 704): with
    /// West to East and a zoom in the picture's right edge comes from 712 to 710.8 (M6.1279 had kept it at 712).
    #[test]
    fn a_dvd_slide_lies_in_the_active_width() {
        #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
        use super::{Motion, MovingSlide, OpenSlide, disc_target};
        use disccraft_mpeg2venc::Standard;
        let dvd = disc_target(Standard::Ntsc, false);
        let place = |size: (u32, u32), par| {
            placement(
                size.0,
                size.1,
                par,
                (720, 480),
                dvd,
                SlideFit::ScaleAndMatte,
            )
            .map(|p| (p.x, p.y, p.width, p.height))
        };
        assert_eq!(place((640, 480), (1, 1)), Some((8, 0, 704, 480)));
        assert_eq!(place((960, 720), (1, 1)), Some((8, 0, 704, 480)));
        assert_eq!(place((1920, 1080), (1, 1)), Some((0, 56, 720, 368)));
        assert_eq!(place((720, 480), (8, 9)), Some((0, 0, 720, 480)));
        assert_eq!(
            placement(
                640,
                480,
                (1, 1),
                (720, 480),
                disc_target(Standard::Ntsc, true),
                SlideFit::ScaleAndMatte
            )
            .map(|p| (p.x, p.width)),
            Some((96, 528))
        );
        // M6.1282: on PAL in the middle 702 (Encore: 640 x 480 from x 9.5, 702 wide), a 720 x 576 one of 16:15 pixels
        // fills the frame.
        let pal = |size: (u32, u32), par, wide| {
            placement(
                size.0,
                size.1,
                par,
                (720, 576),
                disc_target(Standard::Pal, wide),
                SlideFit::ScaleAndMatte,
            )
            .map(|p| (p.x, p.y, p.width, p.height))
        };
        assert_eq!(pal((640, 480), (1, 1), false), Some((9, 0, 702, 576)));
        assert_eq!(pal((1024, 576), (1, 1), true), Some((9, 0, 702, 576)));
        assert_eq!(pal((720, 576), (16, 15), false), Some((0, 0, 720, 576)));

        let white = vec![255u8; 640 * 480 * 4];
        let moving = MovingSlide::new(&white, (640, 480), (8, 0, 704, 480), (720, 480));
        let west_to_east_in = Motion {
            from: (-1, 0),
            to: (1, 0),
            zoom: 1,
        };
        let slide = OpenSlide::Moving(moving.unwrap(), west_to_east_in);
        // The first and last bright columns of the middle row.
        let lit = |t: f32| {
            let frame = slide.at(t).unwrap();
            let bright: Vec<usize> = (0..720)
                .filter(|x| frame[(240 * 720 + x) * 3] > 128)
                .collect();
            (bright[0], bright[bright.len() - 1])
        };
        assert_eq!(lit(0.0), (8, 711));
        // The edge at 711.4 half way: the last pixel under half lit.
        assert_eq!(lit(0.5).1, 710);
        assert_eq!(lit(1.0).1, 710);
        assert!(lit(1.0).0 < 8);
    }

    /// M6.1273: the picture's edges on the frame as Encore CS6's DVD of a 4:3 grid slide showed them (in frame widths
    /// from the frame's centre, ±0.5 at its sides): a zoom in grows the picture to 1.15 times about the middle; West to
    /// East with a zoom in keeps the east edge on the frame's right all along; North to South with a zoom out keeps the
    /// north edge on top; Northwest to Center with a zoom in is a zoom in about the middle; a pan without zoom goes from
    /// edge to edge at 1.15 times.
    #[test]
    fn pans_and_zooms_as_encore() {
        use super::{MOTION_SCALE, Motion};
        // The picture's left and right (or top and bottom) edges on the frame: its centre is at `-at * scale`.
        let edges = |motion: Motion, t: f32, down: bool| {
            let (scale, x, y) = motion.at(t);
            let middle = -(if down { y } else { x }) * scale;
            (middle - scale / 2.0, middle + scale / 2.0)
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!((MOTION_SCALE - 1.15).abs() < 1e-6);
        let zoom_in = Motion {
            from: (0, 0),
            to: (0, 0),
            zoom: 1,
        };
        let (left, right) = edges(zoom_in, 1.0, false);
        assert!(near(left, -0.575) && near(right, 0.575));
        let west_to_east_in = Motion {
            from: (-1, 0),
            to: (1, 0),
            zoom: 1,
        };
        for t in [0.0, 0.25, 0.5, 1.0] {
            assert!(near(edges(west_to_east_in, t, false).1, 0.5), "{t}");
            let (top, bottom) = edges(west_to_east_in, t, true);
            assert!(near(top, -bottom), "{t}");
        }
        assert!(near(edges(west_to_east_in, 0.0, false).0, -0.5));
        assert!(near(
            edges(west_to_east_in, 1.0, false).0,
            0.5 - MOTION_SCALE
        ));
        let north_to_south_out = Motion {
            from: (0, -1),
            to: (0, 1),
            zoom: -1,
        };
        for t in [0.0, 0.5, 1.0] {
            assert!(near(edges(north_to_south_out, t, true).0, -0.5), "{t}");
        }
        let northwest_to_center_in = Motion {
            from: (-1, -1),
            to: (0, 0),
            zoom: 1,
        };
        for t in [0.0, 0.3, 1.0] {
            assert_eq!(northwest_to_center_in.at(t), zoom_in.at(t));
        }
        let northwest_to_center = Motion {
            from: (-1, -1),
            to: (0, 0),
            zoom: 0,
        };
        assert!(near(edges(northwest_to_center, 0.0, false).0, -0.5));
        assert!(near(edges(northwest_to_center, 0.0, true).0, -0.5));
        assert_eq!(northwest_to_center.at(1.0), (MOTION_SCALE, 0.0, 0.0));
        let north_to_south = Motion {
            from: (0, -1),
            to: (0, 1),
            zoom: 0,
        };
        assert!(near(edges(north_to_south, 0.0, true).0, -0.5));
        assert!(near(edges(north_to_south, 1.0, true).1, 0.5));
    }

    /// M6.801: a slide moves by the same step in every frame that shows it, through the transitions at its cuts too.
    /// M6.1329: at 25 frames a second it comes to its end on the frame after the last that shows it.
    #[test]
    fn a_slide_moves_through_its_transitions() {
        use super::{CutFrames, Show};
        let both = |half| CutFrames {
            before: half,
            after: half,
        };
        let show = Show {
            cuts: vec![both(0), both(15), both(10)],
            frames: &[60, 90, 40],
            late: false,
            film: false,
            held: Vec::new(),
        };
        for (slide, shown) in [(0, 75), (1, 115), (2, 50)] {
            let step = 1.0 / shown as f32;
            let moments: Vec<f32> = (0..shown)
                .map(|position| show.moment_of_lead(slide, position, None))
                .collect();
            assert_eq!(moments.first(), Some(&0.0));
            assert_eq!(moments.last(), Some(&((shown - 1) as f32 / shown as f32)));
            for pair in moments.windows(2) {
                let &[from, to] = pair else { continue };
                assert!((to - from - step).abs() < 1e-5, "{slide}: {from} {to}");
            }
        }
        // Its own first frame comes after the transition's first half.
        assert!((show.moment(1, 0) - 15.0 / 115.0).abs() < 1e-6);
        assert_eq!(show.moment(0, 0), 0.0);
        // After its last frame the transition's second half shows it to the frame before its end.
        assert!((show.moment(1, 99) - 114.0 / 115.0).abs() < 1e-6);
        let one = Show {
            cuts: vec![both(0)],
            frames: &[1],
            late: false,
            film: false,
            held: Vec::new(),
        };
        assert_eq!(one.moment(0, 0), 0.0);
        // M6.802: a held slide has come to its end on its own last frame, and stays there in the transition after it.
        let held = Show {
            cuts: vec![
                both(0),
                CutFrames {
                    before: 0,
                    after: 30,
                },
            ],
            frames: &[60, 90],
            late: false,
            film: false,
            held: vec![true, false],
        };
        assert!(held.moment(0, 58) < 1.0);
        assert_eq!((held.moment(0, 59), held.moment(0, 89)), (1.0, 1.0));
        assert_eq!(held.moment(1, 0), 0.0);
        assert!((held.moment(1, 89) - 89.0 / 90.0).abs() < 1e-6);
    }

    /// M6.1329: at 25 frames a second a moving slide keeps the time of Encore's PAL Blu-ray and DVD: on its PAL SD
    /// Blu-ray (nine slides of 6 seconds, 2-second transitions, West to East on the first and the last; the picture
    /// went its 108 pixels' way) the picture's place in field `f` from the first that shows the slide was `f / 350` on
    /// both (the last never comes to its end), and on its DVD of a show of 4 and 5 seconds `p / 113` and `p / 162` in
    /// frame `p`: from the first field (frame) that shows it, as the transitions move from their first field, to the
    /// one after its last.
    #[test]
    fn a_moving_slide_keeps_encores_time_at_25() {
        use super::{Show, cut_frames};
        let frames = [150_u64; 9];
        let halves = [0, 25, 25, 25, 25, 25, 25, 25, 25];
        let none = [false; 9];
        let show = Show {
            cuts: cut_frames(&frames, &halves, &none),
            frames: &frames,
            late: false,
            film: false,
            held: none.to_vec(),
        };
        let near = |got: f32, want: f32| (got - want).abs() < 1e-6;
        for slide in [0, 8] {
            for field in 0..350_u64 {
                let got = show.moment_of_lead(slide, field / 2, Some(field % 2 == 1));
                assert!(near(got, field as f32 / 350.0), "{slide} {field}: {got}");
            }
            for position in 0..175_u64 {
                let got = show.moment_of_lead(slide, position, None);
                assert!(
                    near(got, position as f32 / 175.0),
                    "{slide} {position}: {got}"
                );
            }
        }
        // A held slide comes to its end on its last field, where the disc stops.
        let mut held = none;
        held[4] = true;
        let show = Show {
            cuts: cut_frames(&frames, &halves, &held),
            frames: &frames,
            late: false,
            film: false,
            held: held.to_vec(),
        };
        assert_eq!(show.moment_of_lead(4, 174, Some(true)), 1.0);
        assert!(show.moment_of_lead(4, 174, Some(false)) < 1.0);
    }

    /// M6.1338: at 24 frames a second a moving slide and a transition keep the time of Encore's 1080p Blu-ray: measured
    /// on a show of three 6-second slides with 2-second Cross Dissolves, West to East on the first and the last (the
    /// first went 1.7246 pixels a frame from 0, 288 / 167; the last stood at 85.66 pixels 49 frames from its transition's
    /// first frame, 50 / 168 of its way; the dissolve was `(j + 1) / 48` at its frame `j`).
    #[test]
    fn a_moving_slide_keeps_encores_time_at_24() {
        use super::{FILM, Show, cut_frames, transition_alpha};
        let frames = [144_u64; 3];
        let halves = [0, 24, 24];
        let none = [false; 3];
        let show = Show {
            cuts: cut_frames(&frames, &halves, &none),
            frames: &frames,
            late: false,
            film: true,
            held: none.to_vec(),
        };
        let near = |got: f32, want: f32| (got - want).abs() < 1e-6;
        for position in 0..168_u64 {
            let first = show.moment_of_lead(0, position, None);
            assert!(
                near(first, (position as f32 / 167.0).min(1.0)),
                "{position}: {first}"
            );
            let last = show.moment_of_lead(2, position, None);
            assert!(
                near(last, (position + 1) as f32 / 168.0),
                "{position}: {last}"
            );
        }
        for position in 0..48_u64 {
            let got = transition_alpha(position, 48, FILM);
            assert!(near(got, (position + 1) as f32 / 48.0), "{position}: {got}");
        }
        // 25 is as it was.
        assert!(near(transition_alpha(0, 50, (25, 1)), 0.0));
    }

    /// M6.1302: at 29.97 frames a second a moving slide keeps the time of Encore's interlaced Blu-ray and DVD: measured
    /// on its NTSC SD Blu-ray (seven slides of 6 seconds, 2-second transitions, West to East on the first, fourth and
    /// last; the picture went 0.25714, 0.22594 and 0.25837 pixels a field, its 108 pixels' way), the picture's place in
    /// field `f` from the first that shows the slide was `f / 420` on the first slide, `(f - 2) / 478` on the fourth
    /// (Encore had it held, and went on through the transition after it) and `(f - 2) / 418` on the last, which never
    /// comes to its end; on its DVD of the same show in frame `p` `p / 210` on the first and `(p - 1) / 209` on the
    /// last (0.51425 pixels a frame). A held slide still comes to its end on its last field (frame).
    #[test]
    fn a_moving_slide_keeps_encores_time_at_29_97() {
        use super::{Show, cut_frames};
        let frames = [180_u64; 7];
        let halves = [0, 30, 30, 30, 30, 30, 30];
        let moment = |held: &[bool], slide: usize, field: u64| {
            let show = Show {
                cuts: cut_frames(&frames, &halves, held),
                frames: &frames,
                late: true,
                film: false,
                held: held.to_vec(),
            };
            show.moment_of_lead(slide, field / 2, Some(field % 2 == 1))
        };
        let none = [false; 7];
        let near = |got: f32, want: f32| (got - want).abs() < 1e-6;
        // The first slide: shown by 210 frames, 420 fields.
        for field in 0..420 {
            assert!(
                near(moment(&none, 0, field), field as f32 / 420.0),
                "{field}"
            );
        }
        // The fourth: 240 frames from the first of the transition that brings it in, still for its first two fields.
        assert_eq!((moment(&none, 3, 0), moment(&none, 3, 1)), (0.0, 0.0));
        for field in 2..480 {
            assert!(
                near(moment(&none, 3, field), (field - 2) as f32 / 478.0),
                "{field}"
            );
        }
        // The last: 210 frames, and 417 / 418 of the way on its last field.
        for field in 2..420 {
            assert!(
                near(moment(&none, 6, field), (field - 2) as f32 / 418.0),
                "{field}"
            );
        }
        // Held, the fourth is shown by 210 frames and comes to its end on the last of their fields, where the disc stops.
        let held = [false, false, false, true, false, false, false];
        assert_eq!(moment(&held, 3, 1), 0.0);
        assert!(near(moment(&held, 3, 210), 208.0 / 417.0));
        assert_eq!(moment(&held, 3, 419), 1.0);
        // On a canvas of frames (a DVD's) the same a frame at a time.
        let frame = |held: &[bool], slide: usize, position: u64| {
            let show = Show {
                cuts: cut_frames(&frames, &halves, held),
                frames: &frames,
                late: true,
                film: false,
                held: held.to_vec(),
            };
            show.moment_of_lead(slide, position, None)
        };
        for position in 0..210 {
            assert!(
                near(frame(&none, 0, position), position as f32 / 210.0),
                "{position}"
            );
        }
        assert_eq!(frame(&none, 6, 0), 0.0);
        for position in 1..210 {
            assert!(
                near(frame(&none, 6, position), (position - 1) as f32 / 209.0),
                "{position}"
            );
        }
        assert!(near(frame(&none, 3, 120), 119.0 / 239.0));
        assert!(near(frame(&held, 3, 105), 104.0 / 208.0));
        assert_eq!(frame(&held, 3, 209), 1.0);
        // Not at 25 frames a second: the field's place over the fields that show it (M6.1329).
        let show = Show {
            cuts: cut_frames(&frames, &halves, &none),
            frames: &frames,
            late: false,
            film: false,
            held: none.to_vec(),
        };
        assert!(near(show.moment_of_lead(6, 0, Some(true)), 1.0 / 420.0));
        assert!(near(show.moment_of_lead(6, 209, Some(true)), 419.0 / 420.0));
    }

    /// M6.1294: on a canvas of two fields a moving slide's fields share its time evenly, the bottom one half a frame
    /// after the top one, as Encore's 1080i Blu-ray pans and zooms; the two are woven into the frame, and a transition
    /// mixes each field's own pictures.
    #[test]
    fn a_moving_slide_is_drawn_field_by_field() {
        use super::{Canvas, CutFrames, Show, cut_frame, weave};
        let show = Show {
            cuts: vec![CutFrames::default()],
            frames: &[60],
            late: false,
            film: false,
            held: Vec::new(),
        };
        // M6.1329: to the field after the last one at 25 frames a second.
        for field in 0..120_u64 {
            let got = show.moment_of_lead(0, field / 2, Some(field % 2 == 1));
            let want = field as f32 / 120.0;
            assert!((got - want).abs() < 1e-6, "{field}: {got} {want}");
        }
        assert_eq!(show.moment_of_lead(0, 0, None), 0.0);
        assert!((show.moment_of_lead(0, 59, None) - 59.0 / 60.0).abs() < 1e-6);
        // Even lines from the first picture, odd ones from the second; M6.1313: the other way round with the bottom
        // field first.
        let lines = |bottom_first| {
            weave(vec![1; 2 * 3 * 4], &[2; 2 * 3 * 4], (2, bottom_first))
                .chunks(6)
                .map(|line| line.to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            lines(false),
            [[1; 6], [2; 6], [1; 6], [2; 6]].map(Vec::from)
        );
        assert_eq!(lines(true), [[2; 6], [1; 6], [2; 6], [1; 6]].map(Vec::from));
        // A Cross Dissolve half way from black to a slide that is white in the top field and grey in the bottom one.
        let canvas = Canvas {
            width: 4,
            height: 4,
            target: super::SIXTEEN_NINE,
            fps: (25, 1),
            beside: false,
            fields: true,
            bottom_first: false,
        };
        let dissolve = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 2.0,
            options: crate::transitions::Options::FIRST,
        };
        let (black, white, grey) = (vec![0_u8; 48], vec![250_u8; 48], vec![100_u8; 48]);
        let mixed = cut_frame(
            dissolve,
            ((&black, &white), Some((&black, &grey))),
            (25, 50),
            canvas,
        );
        let lines: Vec<u8> = (0..4)
            .filter_map(|line| mixed.get(line * 12).copied())
            .collect();
        assert_eq!(lines, [125, 51, 125, 51]);
    }

    /// M6.925: two pictures mixed without a call for every sample are what rounding each gives.
    #[test]
    fn mixed_samples_are_rounded() {
        let levels = |step: usize| (0..65_536).map(move |at| (at / step % 256) as u8);
        let (from, to): (Vec<u8>, Vec<u8>) = (levels(256).collect(), levels(1).collect());
        for part in 0..=60 {
            let alpha = part as f32 / 60.0;
            let mixed = super::blend_rgb(&from, &to, alpha);
            for ((a, b), mixed) in from.iter().zip(&to).zip(mixed) {
                let plain = (f32::from(*a) * (1.0 - alpha) + f32::from(*b) * alpha).round() as u8;
                assert_eq!(mixed, plain, "{a} to {b}, {alpha}");
            }
        }
    }

    /// M6.801: in a cross dissolve both slides go on moving: a line on each is further along in every frame that shows
    /// it (they had stood still there).
    #[test]
    fn slides_go_on_moving_while_they_dissolve() -> Result<(), Box<dyn Error>> {
        use super::{Canvas, Motion, SlideInput, SlideTransition, Transition, for_each_frame};
        let dir = disccraft_test_support::TempDir::new("transcode-moving-slides")?;
        // A red line on one photo, a blue one on the other, 24 pixels wide in the middle of 960 x 540.
        let mut slides = Vec::new();
        for (name, colour) in [("red.png", [255, 0, 0]), ("blue.png", [0, 0, 255])] {
            let path = dir.path().join(name);
            let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
            let mut encoder = png::Encoder::new(file, 960, 540);
            encoder.set_color(png::ColorType::Rgb);
            let row = (0..960).flat_map(|x| {
                if (468..492).contains(&x) {
                    colour
                } else {
                    [0; 3]
                }
            });
            let picture = row.collect::<Vec<u8>>().repeat(540);
            encoder.write_header()?.write_image_data(&picture)?;
            slides.push(SlideInput {
                image: path,
                seconds: 2.0,
                fit: SlideFit::ScaleAndMatte,
                transition: None,
                motion: Some(Motion {
                    from: (1, 0),
                    to: (-1, 0),
                    zoom: 0,
                }),
                opaque: false,
                held: false,
            });
        }
        let canvas = Canvas {
            width: 320,
            height: 180,
            target: SIXTEEN_NINE,
            fps: (10, 1),
            beside: true,
            fields: false,
            bottom_first: false,
        };
        let transition = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 1.0,
            options: crate::transitions::Options::FIRST,
        };
        // Where each line's middle is in each frame, as the mean column weighed by its colour.
        let mut lines: [Vec<Option<f64>>; 2] = Default::default();
        for_each_frame(
            &slides,
            &[20, 20],
            transition,
            canvas,
            0..40,
            &mut |rgb, still| {
                assert_eq!(still, None);
                let row = rgb.get(90 * 320 * 3..91 * 320 * 3).unwrap_or_default();
                for (channel, line) in [0, 2].into_iter().zip(&mut lines) {
                    let levels = row.iter().skip(channel).step_by(3).map(|v| f64::from(*v));
                    let total: f64 = levels.clone().sum();
                    let places: f64 = levels.enumerate().map(|(x, v)| x as f64 * v).sum();
                    line.push((total > 60.0).then(|| places / total));
                }
                Ok(())
            },
        )?;
        // 25 frames each, five of them past the cut: the same step of the 34 pixels' way in each.
        for (line, shown) in lines.iter().zip([0..25, 15..40]) {
            assert_eq!(line.len(), 40);
            let places: Vec<f64> = line.iter().flatten().copied().collect();
            assert!(places.len().abs_diff(shown.len()) <= 2, "{line:?}");
            for pair in places.windows(2) {
                let &[from, to] = pair else { continue };
                assert!((0.7..2.6).contains(&(to - from)), "{from} {to}: {line:?}");
            }
        }
        Ok(())
    }

    /// M6.1284: a slide of a picture that the media reader's test for MPEG takes for a transport stream (a PNG of a grey of
    /// 71, 0x47, stored; a BMP of it) is drawn in that grey, and the check before a build finds it can be a slide; it could
    /// not be read.
    #[test]
    fn a_slide_like_a_transport_stream_is_drawn() -> Result<(), Box<dyn Error>> {
        use super::{
            Canvas, SlideInput, SlideTransition, Transition, for_each_frame, slide_decodes,
        };
        use disccraft_test_support::pictures::{flat_bmp, stored_png};
        let dir = disccraft_test_support::TempDir::new("transcode-slide-not-mpeg")?;
        for (name, bytes) in [
            ("grey.png", stored_png(720, 480, [71; 3])),
            ("grey.bmp", flat_bmp(720, 480, [71; 3])),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes)?;
            slide_decodes(&path)?;
            let slides = [SlideInput {
                image: path,
                seconds: 1.0,
                fit: SlideFit::ScaleAndMatte,
                transition: None,
                motion: None,
                opaque: false,
                held: false,
            }];
            let canvas = Canvas {
                width: 320,
                height: 180,
                target: SIXTEEN_NINE,
                fps: (10, 1),
                beside: true,
                fields: false,
                bottom_first: false,
            };
            let transition = Transition {
                kind: SlideTransition::None,
                seconds: 0.0,
                options: crate::transitions::Options::FIRST,
            };
            let mut middles = Vec::new();
            for_each_frame(&slides, &[10], transition, canvas, 0..1, &mut |rgb, _| {
                let at = (90 * 320 + 160) * 3;
                middles.push(rgb.get(at..at + 3).unwrap_or_default().to_vec());
                Ok(())
            })?;
            assert_eq!(middles, [vec![71; 3]], "{name}");
        }
        Ok(())
    }

    /// M6.1029: the pictures from one on to another are those of the whole show, whatever slides they are drawn from.
    #[test]
    fn a_part_of_a_show_is_the_same_pictures() -> Result<(), Box<dyn Error>> {
        use super::{Canvas, SlideInput, SlideTransition, Transition, for_each_frame};
        let dir = disccraft_test_support::TempDir::new("transcode-part-of-a-show")?;
        let mut slides = Vec::new();
        for level in [0_u8, 50, 100, 150, 200] {
            let path = dir.path().join(format!("{level}.png"));
            let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
            let encoder = png::Encoder::new(file, 16, 9);
            encoder.write_header()?.write_image_data(&[level; 16 * 9])?;
            slides.push(SlideInput {
                image: path,
                seconds: 1.0,
                fit: SlideFit::ScaleAndMatte,
                // (The third slide is cut to: the second's transition out of it, M6.1283.)
                transition: (level == 50).then_some(Transition::NONE),
                motion: None,
                opaque: false,
                held: false,
            });
        }
        let canvas = Canvas {
            width: 32,
            height: 18,
            target: SIXTEEN_NINE,
            fps: (10, 1),
            beside: true,
            fields: false,
            bottom_first: false,
        };
        let transition = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.6,
            options: crate::transitions::Options::FIRST,
        };
        let counts = [7, 10, 8, 10, 9];
        let drawn = |frames: std::ops::Range<u64>| {
            let mut pictures = Vec::new();
            for_each_frame(
                &slides,
                &counts,
                transition,
                canvas,
                frames,
                &mut |rgb, still| {
                    pictures.push((rgb.to_vec(), still));
                    Ok(())
                },
            )
            .map(|()| pictures)
        };
        let whole = drawn(0..44)?;
        assert_eq!(whole.len(), 44);
        for frames in [
            0..7,
            0..17,
            5..9,
            7..17,
            14..16,
            17..25,
            18..44,
            30..44,
            43..44,
        ] {
            let expected = whole.get(frames.start as usize..frames.end as usize);
            assert!(
                Some(drawn(frames.clone())?.as_slice()) == expected,
                "{frames:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn slides_are_matted_cropped_or_left_alone() {
        // A 2:1 picture in the 4:3 frame (720 anamorphic pixels wide, so 2:1 is 320 of the 480 lines).
        assert_eq!(
            placement(
                1440,
                720,
                (1, 1),
                (720, 480),
                FOUR_THREE,
                SlideFit::ScaleAndMatte
            ),
            Some(Placement {
                x: 0,
                y: 80,
                width: 720,
                height: 320
            })
        );
        // Cropped: as tall as the frame, wider than it, centred (sticks out on both sides).
        assert_eq!(
            placement(
                1440,
                720,
                (1, 1),
                (720, 480),
                FOUR_THREE,
                SlideFit::ScaleAndCrop
            ),
            Some(Placement {
                x: -180,
                y: 0,
                width: 1080,
                height: 480
            })
        );
        // Not scaled: pixel for pixel, centred.
        assert_eq!(
            placement(360, 240, (1, 1), (720, 480), FOUR_THREE, SlideFit::NoScale),
            Some(Placement {
                x: 180,
                y: 120,
                width: 360,
                height: 240
            })
        );
        assert_eq!(
            placement(0, 240, (1, 1), (720, 480), FOUR_THREE, SlideFit::NoScale),
            None
        );
    }

    /// A square picture fills three quarters of a 4:3 frame's width (540 of the 720 anamorphic pixels), and
    /// 1080 of an HD frame's 1920 square ones. (Up to M10.6 the width came from the frame's height: 360.)
    #[test]
    fn a_tall_slide_is_pillarboxed_at_its_shape() {
        assert_eq!(
            placement(
                600,
                600,
                (1, 1),
                (720, 480),
                FOUR_THREE,
                SlideFit::ScaleAndMatte
            ),
            Some(Placement {
                x: 90,
                y: 0,
                width: 540,
                height: 480
            })
        );
        assert_eq!(
            placement(
                600,
                600,
                (1, 1),
                (1920, 1080),
                SIXTEEN_NINE,
                SlideFit::ScaleAndMatte
            ),
            Some(Placement {
                x: 420,
                y: 0,
                width: 1080,
                height: 1080
            })
        );
        // A 4:3 SD frame's own anamorphic picture (8:9 pixels) fills it.
        assert_eq!(
            placement(
                720,
                480,
                (8, 9),
                (720, 480),
                FOUR_THREE,
                SlideFit::ScaleAndMatte
            ),
            Some(Placement {
                x: 0,
                y: 0,
                width: 720,
                height: 480
            })
        );
    }

    #[test]
    fn transitions_blend_towards_the_next_slide() {
        let from = vec![0_u8, 0, 0, 0, 0, 0];
        let to = vec![200_u8, 200, 200, 200, 200, 200];
        let plain = crate::transitions::Look::plain;
        assert_eq!(
            transition_frame(
                plain(SlideTransition::CrossDissolve),
                &from,
                &to,
                0.5,
                (2, 1)
            ),
            vec![100; 6]
        );
        // The wipe shows the next slide on the left of the edge.
        assert_eq!(
            transition_frame(plain(SlideTransition::Wipe), &from, &to, 0.5, (2, 1)),
            vec![200, 200, 200, 0, 0, 0]
        );
        // M6.1286: from the right with its options (drawn by the other transitions' renderer).
        let mut leftwards = plain(SlideTransition::Wipe);
        leftwards.options.direction = crate::transitions::Direction::EastToWest;
        assert_eq!(
            transition_frame(leftwards, &from, &to, 0.5, (2, 1)),
            vec![0, 0, 0, 200, 200, 200]
        );
        // A dip to black is black in the middle.
        assert_eq!(
            transition_frame(plain(SlideTransition::DipToBlack), &from, &to, 0.5, (2, 1)),
            vec![0; 6]
        );
        assert_eq!(
            transition_frame(plain(SlideTransition::DipToBlack), &from, &to, 0.75, (2, 1)),
            vec![100; 6]
        );
    }

    #[test]
    fn a_transition_never_swallows_a_slide() {
        // 30 frames each; a 20-frame half is cut to 15 (half of the shorter neighbour), the first slide has none.
        let cuts = |frames: &[u64], wanted: &[u64], held: &[bool]| -> Vec<(u64, u64)> {
            cut_frames(frames, wanted, held)
                .iter()
                .map(|cut| (cut.before, cut.after))
                .collect()
        };
        assert_eq!(
            cuts(&[30, 30, 10], &[20, 20, 20], &[]),
            [(0, 0), (15, 15), (5, 5)]
        );
        // Each cut has its own wanted half (a slide with its own transition).
        assert_eq!(
            cuts(&[30, 30, 30], &[20, 4, 0], &[false; 3]),
            [(0, 0), (4, 4), (0, 0)]
        );
        assert_eq!(cuts(&[30], &[20], &[true]), [(0, 0)]);
        // M6.802: after a held slide it comes whole after the cut, in at most half of the slide coming in.
        assert_eq!(
            cuts(
                &[30, 30, 60, 60],
                &[0, 4, 20, 20],
                &[true, true, false, true]
            ),
            [(0, 0), (0, 8), (0, 30), (20, 20)]
        );
        assert_eq!(transition_half_frames(Transition::NONE, (30_000, 1001)), 0);
        assert_eq!(
            transition_half_frames(
                Transition {
                    kind: SlideTransition::CrossDissolve,
                    seconds: 2.0,
                    options: crate::transitions::Options::FIRST,
                },
                (25, 1)
            ),
            25
        );
        // 23.976 for an HD Blu-ray disc: a one-second half is 24 frames.
        assert_eq!(
            transition_half_frames(
                Transition {
                    kind: SlideTransition::CrossDissolve,
                    seconds: 2.0,
                    options: crate::transitions::Options::FIRST,
                },
                (24_000, 1001)
            ),
            24
        );
        // M6.1291: Encore's steps. NTSC's 60 frames: two of the slide going out, then 1/59 a frame.
        let ntsc = (30_000, 1001);
        assert!(transition_alpha(0, 60, ntsc).abs() < 1e-6);
        assert!(transition_alpha(1, 60, ntsc).abs() < 1e-6);
        assert!((transition_alpha(30, 60, ntsc) - 29.0 / 59.0).abs() < 1e-6);
        assert!((transition_alpha(59, 60, ntsc) - 58.0 / 59.0).abs() < 1e-6);
        // PAL's 50: one of the slide going out, then 1/50 a frame.
        assert!(transition_alpha(0, 50, (25, 1)).abs() < 1e-6);
        assert!((transition_alpha(1, 50, (25, 1)) - 0.02).abs() < 1e-6);
        assert!((transition_alpha(49, 50, (25, 1)) - 0.98).abs() < 1e-6);
        // Too short for those steps: the middle of the frames.
        assert!((transition_alpha(0, 1, (25, 1)) - 0.5).abs() < 1e-6);
        assert!((transition_alpha(0, 2, ntsc) - 1.0 / 3.0).abs() < 1e-6);
    }

    /// M6.1292: an HD Blu-ray's 1080i transition is drawn field by field, as Encore's: the top field at the frame's
    /// moment, the bottom one half a step later (`(f - 2) / 118` for field `f` of 60 frames at 29.97), the two woven
    /// together; a border's band is twice as many lines high on each field.
    #[test]
    fn hd_transitions_are_drawn_field_by_field() {
        use super::{Canvas, cut_frame, field_alpha};
        let ntsc = (30_000, 1001);
        for field in 0..120_u64 {
            let want = (field as f32 - 2.0).max(0.0) / 118.0;
            let got = field_alpha(field / 2, 60, ntsc, field % 2 == 1);
            assert!((got - want).abs() < 1e-6, "{field}: {got} {want}");
        }
        assert!((field_alpha(10, 50, (25, 1), true) - 10.5 / 50.0).abs() < 1e-6);
        // A Cross Dissolve from black to white on a 1080i canvas: each frame's even lines at the top field's moment,
        // its odd ones at the bottom field's.
        let canvas = |fields| Canvas {
            width: 4,
            height: 4,
            target: super::SIXTEEN_NINE,
            fps: ntsc,
            beside: false,
            fields,
            bottom_first: false,
        };
        let (black, white) = (vec![0_u8; 48], vec![255_u8; 48]);
        let dissolve = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 2.0,
            options: crate::transitions::Options::FIRST,
        };
        let woven = cut_frame(dissolve, ((&black, &white), None), (30, 60), canvas(true));
        let near = |value: Option<&u8>, alpha: f32| {
            value.is_some_and(|value| (f32::from(*value) - alpha * 255.0).abs() <= 0.5)
        };
        for (line, want) in [(0, 58.0), (1, 59.0), (2, 58.0), (3, 59.0)] {
            assert!(
                near(woven.get(line * 12), want / 118.0),
                "{line}: {woven:?}"
            );
        }
        let whole = cut_frame(dissolve, ((&black, &white), None), (30, 60), canvas(false));
        assert!(whole.iter().all(|value| near(Some(value), 29.0 / 59.0)));
        // A bordered Wipe from the north half way on a 32 x 18 canvas (square pixels, M6.1302: the band is its width
        // across in lines): 12 lines on each field's, 6 on a frame's.
        let canvas = |fields| Canvas {
            width: 32,
            height: 18,
            fps: (25, 1),
            ..canvas(fields)
        };
        let wipe = Transition {
            kind: SlideTransition::Wipe,
            seconds: 2.0,
            options: crate::transitions::Options {
                direction: crate::transitions::Direction::NorthToSouth,
                border_width: 6.0,
                border_color: [255, 0, 255],
                ..crate::transitions::Options::FIRST
            },
        };
        let (red, blue) = ([200_u8, 0, 0].repeat(576), [0_u8, 0, 200].repeat(576));
        let banded = |fields| {
            let drawn = cut_frame(wipe, ((&red, &blue), None), (25, 50), canvas(fields));
            (0..18)
                .filter(|line| drawn.get(line * 96..line * 96 + 3) == Some(&[255, 0, 255][..]))
                .count()
        };
        assert_eq!(banded(false), 6);
        assert_eq!(banded(true), 12);
    }

    /// M6.1351: a DVD's frames are drawn whole, each at one moment, as Encore's DVD project draws them (its transitions'
    /// first frames are its still's picture, the grid's lines as sharp): a slide of white and black lines by turns keeps
    /// them, its first line too, in its own frames and through its dissolve to black, the black lines black (M6.1338
    /// had drawn them field by field and mixed the two fields into grey, as Encore's DVD built from its Blu-ray project).
    #[test]
    fn a_dvds_frames_are_drawn_whole_each_at_one_moment() -> Result<(), Box<dyn Error>> {
        use super::{SlideInput, SlideTransition, Transition, disc_canvas, each_frame420};
        use disccraft_mpeg2venc::Standard;
        let dir = disccraft_test_support::TempDir::new("transcode-dvd-whole-frames")?;
        let dissolve = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.5,
            options: crate::transitions::Options::FIRST,
        };
        // Each frame: the first line, and a white and a black line in the middle, at the middle column. The slides as
        // high as the frame (4:3, square pixels), each line on its own.
        let mut frames = Vec::new();
        for (standard, (width, height)) in
            [(Standard::Ntsc, (640, 480)), (Standard::Pal, (768, 576))]
        {
            let mut slides = Vec::new();
            for (name, lined) in [("lines", true), ("black", false)] {
                let path = dir.path().join(format!("{name}-{height}.png"));
                let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
                let mut encoder = png::Encoder::new(file, width, height);
                encoder.set_color(png::ColorType::Rgb);
                let line_bytes = usize::try_from(width)? * 3;
                let picture: Vec<u8> = (0..height)
                    .flat_map(|line| vec![if lined && line % 2 == 0 { 255 } else { 0 }; line_bytes])
                    .collect();
                encoder.write_header()?.write_image_data(&picture)?;
                slides.push(SlideInput {
                    image: path,
                    seconds: 1.0,
                    fit: SlideFit::ScaleAndMatte,
                    transition: None,
                    motion: None,
                    opaque: false,
                    held: false,
                });
            }
            let mut levels = Vec::new();
            each_frame420(
                &slides,
                &[25, 25],
                dissolve,
                disc_canvas(standard, false, false),
                0..u64::MAX,
                &mut |_, frame| {
                    let at = |line: usize| {
                        frame
                            .y
                            .get(line * 720 + 360)
                            .map_or(0, |level| i32::from(*level))
                    };
                    levels.push([at(0), at(200), at(201)]);
                    Ok(())
                },
            )?;
            frames.push(levels);
        }
        for levels in &frames {
            assert_eq!(levels.len(), 50);
            // The slide's own frames: its lines as they are.
            assert!(
                levels
                    .first()
                    .is_some_and(|[top, white, black]| *top > 230 && *white > 230 && *black < 20),
                "{levels:?}"
            );
            // Every frame: the black lines black, the white ones fading to them.
            assert!(levels.iter().all(|[_, _, black]| *black < 20), "{levels:?}");
            assert!(
                levels.windows(2).all(|pair| match pair {
                    [[top, white, _], [next_top, next_white, _]] =>
                        next_white <= white && next_top <= top,
                    _ => true,
                }),
                "{levels:?}"
            );
            assert!(
                levels
                    .iter()
                    .filter(|[top, white, _]| (60..200).contains(white) && (top - white).abs() < 8)
                    .count()
                    >= 4,
                "{levels:?}"
            );
            assert!(
                levels
                    .last()
                    .is_some_and(|[top, white, _]| *top < 20 && *white < 20),
                "{levels:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_vector_slide_is_letterboxed() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-slide-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let svg = dir.join("wide.svg");
        std::fs::write(
            &svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#0f0"/></svg>"##,
        )?;
        let rgb = slide_picture(
            &svg,
            (720, 480),
            FOUR_THREE,
            (SlideFit::ScaleAndMatte, false),
        )?
        .frame((720, 480))?;
        assert_eq!(rgb.len(), 720 * 480 * 3);
        let at = |x: usize, y: usize| {
            rgb.get((y * 720 + x) * 3..(y * 720 + x) * 3 + 3)
                .map(<[u8]>::to_vec)
        };
        // Black bars above and below, the drawing in the middle.
        assert_eq!(at(360, 10), Some(vec![0, 0, 0]));
        assert_eq!(at(360, 240), Some(vec![0, 255, 0]));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1658: what a show's pictures may take is counted as they were measured: each group of a held picture as much as
    /// one of noise took, also at a rate that gives a group less (an SD Blu-ray's show of noise at 1.17 Mbit/s came out
    /// 144 to 236 KB a group, of a share of 88 KB), and one group more for the start; H.264's no more than one and a half
    /// times what a low rate gives a group (it kept near its rate there); the black's groups next to nothing; the whole no
    /// more than the rate gives it, as the budget gives it (a show that pans all through takes about that).
    #[test]
    fn a_shows_room_is_counted_as_its_pictures_were_measured() {
        let room = super::ShowRoom {
            frames: 1800,
            fps: (30_000, 1001),
            longest: 18,
            groups: 17,
            black_groups: 84,
            turning: 0,
            panning: (0, 0),
            still_group: Some(286_720),
            rate_share: None,
            start_groups: 1,
            black_group: 20_736,
        };
        let held = 18 * 286_720 + 84 * 20_736;
        assert_eq!(room.most_bytes(8_000_000), held);
        assert_eq!(room.most_bytes(1_173_525), held);
        // (A minute at 0.5 Mbit/s: 3,753,750 bytes.)
        assert!(room.most_bytes(500_000).abs_diff(3_753_750) <= 1);
        let panning = super::ShowRoom {
            groups: 100,
            black_groups: 0,
            panning: (1800, 1),
            ..room
        };
        assert!(panning.most_bytes(8_000_000).abs_diff(60_060_000) <= 1);
        let hd_mpeg2 = super::ShowRoom {
            still_group: None,
            start_groups: 0,
            ..room
        };
        let group = 1_000_000.0 * 1001.0 / 30_000.0 * 18.0;
        let expected = (17.0 * group) as u64 + 84 * 20_736;
        assert!(hd_mpeg2.most_bytes(8_000_000).abs_diff(expected) <= 1);
        // (H.264's: where the rate gives a group less than a held picture of noise takes, one and a half times that.)
        let h264 = super::ShowRoom {
            longest: 30,
            groups: 10,
            black_groups: 50,
            still_group: Some(1_013_760),
            rate_share: Some(1500),
            start_groups: 0,
            black_group: 13_312,
            ..room
        };
        let black = 50 * 13_312;
        assert_eq!(h264.most_bytes(25_000_000), 10 * 1_013_760 + black);
        let share = 375_000.0 * 1001.0 / 30_000.0 * 30.0 * 1.5;
        let expected = (10.0 * share) as u64 + black;
        assert!(h264.most_bytes(3_000_000).abs_diff(expected) <= 1);
    }
}
