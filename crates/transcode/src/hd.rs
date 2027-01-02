//! HD transcode for Blu-ray.
//!
//! Decodes a supported media file, scales it to an HD frame, and encodes an elementary stream plus an access-unit
//! index: Annex B H.264, or MPEG-2 MP@HL ([`HdCodec::Mpeg2`]: the interlaced 1920 x 1080 formats, 59.94i / 50i,
//! and since M10.39 the progressive ones, 1080p and 720p). The functions and files named `h264` make either, as the
//! options say.

use std::convert::TryFrom;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use craft_video::h264::{
    Encoder, EncoderConfig, Packet, PacketFormat, Pass, PassStats, Preset, Profile, RateControl,
    YuvFrame,
};
use filmcraft_frame::{Chroma, PixelData, VideoFrame};
use filmcraft_time::Tick;

use crate::decoded_room::{DecodedRoom, Needs, Work, photo_of};
use crate::film_on_card::{Decoded, FilmOnCard};
use crate::film_pictures::{FilmPictures, Shots, picture_at};
use crate::plane_colour::PlanePicture;
use crate::resample::{Samples, Shrink};
use crate::source::Source;
use crate::stream_fields::FieldsFrom;
use crate::{TICKS_PER_SECOND, TranscodeError, io_error};
use std::borrow::Cow;

mod again_room;
mod black;
mod player_buffer;
pub(crate) mod sections;
mod stretches;

pub use crate::decoded_room::set_encodes_at_a_time;
use again_room::room_again;
pub use again_room::set_free_room;
pub use black::{black_picture_sizes, encode_h264_black};

/// HD encoding settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdOptions {
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    /// Frame-rate numerator.
    pub fps_num: u32,
    /// Frame-rate denominator.
    pub fps_den: u32,
    /// Target bitrate in kilobits per second.
    pub target_kbps: u32,
    /// Maximum bitrate in kilobits per second.
    pub max_kbps: u32,
    /// The video coding.
    pub codec: HdCodec,
    /// How hard the MPEG-2 encoder searches for motion: Encore's quality (1 to 5; its "Long Form" MPEG-2
    /// presets' 3, the others' 5). The H.264 encoder has no such setting.
    pub quality: u8,
    /// How the pictures are made (Encore's rendering checkboxes).
    pub rendering: crate::Rendering,
    /// How the bit rate is kept: one-pass VBR (Encore's Blu-ray presets), two-pass VBR (the video is gone through
    /// twice, the first time to measure it) or CBR (the target is also the peak).
    pub mode: crate::RateMode,
    /// H.264 of an interlaced format (1080i, M12.28): the frames are coded as interlaced frames, the top field
    /// first (craft-video's `EncoderConfig::interlaced`; M6.1313: an NTSC SD Blu-ray's the bottom one,
    /// [`HdOptions::bottom_first`]). MPEG-2 HD is always signalled interlaced.
    pub interlaced: bool,
    /// A standard-definition frame (720 x 480 or 720 x 576: an SD Blu-ray's H.264, M10.41) shown 16:9, else 4:3: the
    /// shape of its pixels ([`output_pixel_aspect`], [`stream_sample_aspect`]). An HD frame's is fixed by its size.
    pub wide: bool,
    /// M6.1328: an asset's own GOP and least rate (its Blu-ray quality preset's); the default is DiscCraft's.
    pub preset: HdPreset,
}

/// M6.1328: what a Blu-ray quality preset of the user's sets of an HD encode besides its rates (Encore's GOP Settings and
/// Minimum Bitrate). The default is DiscCraft's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HdPreset {
    /// M Frames (2 or 3: up to M − 1 B pictures between reference pictures; the CPU's H.264 and MPEG-2 only, the hardware
    /// encoders and HEVC code none) and N Frames (the frames of a GOP, no longer than a Blu-ray takes: [`longest_gop`]).
    pub gop: crate::GopShape,
    /// The least bit rate (kbit/s) VBR keeps to, no more than the target: MPEG-2's only
    /// ([`disccraft_mpeg2venc::Encoder::set_min_bitrate`]; the H.264 encoder's rate control has a target and a peak, no
    /// floor). 0: none.
    pub min_kbps: u32,
    /// M6.1332: the order of an interlaced format's fields (Encore's Field Order "Upper" or "Lower" of a preset; the top
    /// one first or not), also of those of an interlaced source of the stream's rate, turned round as Encore's
    /// ([`crate::turned_fields`]); `None`: "Automatic (based on source)", as DiscCraft makes them
    /// ([`HdOptions::bottom_first`], an interlaced source's own order).
    pub field_top_first: Option<bool>,
}

impl HdPreset {
    /// The B pictures between reference pictures: M − 1, else `own`.
    fn b_frames(self, own: u8) -> u8 {
        self.gop.m.map_or(own, |m| m.clamp(2, 3) - 1)
    }
}

/// The video coding of an HD stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HdCodec {
    /// H.264 High Profile, progressive frames.
    #[default]
    H264,
    /// MPEG-2 MP@HL: 1920 x 1080 at 29.97 or 25 frames a second, signalled as interlaced (59.94i / 50i), each frame
    /// coded as one frame picture whose two fields are from the same moment, or (M12.37) from an interlaced source
    /// at that rate, of the source's two moments with the field tools; or (M10.39) a progressive sequence of
    /// 1080 lines at 23.976 or 24, or of 720 lines at 23.976, 24, 50 or 59.94 frames a second.
    Mpeg2,
    /// M12.43: H.265 / HEVC Main 10 (Ultra HD Blu-ray's codec, 3840 x 2160 or 1920 x 1080), progressive frames: I and
    /// P pictures (craft-video's encoder does not reorder), an IDR picture each second at most (the format's 1.001 s),
    /// BT.709 colour, the 8-bit pictures carried at 10 bits. Annex B with an access unit delimiter before every
    /// picture and the parameter sets before every IDR picture. One pass (a two-pass encode is made in one).
    Hevc,
}

/// M6.1215: the colours a stream's pictures are made in and its VUI says (H.264 E.2.1, in H.273's code points), always at
/// 16–235.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamColours {
    /// `video_format`: 1 PAL, 2 NTSC, 5 unspecified.
    pub video_format: u8,
    /// `colour_primaries`: 1 BT.709, 5 BT.470 System B, G (625 lines), 6 SMPTE 170M (525 lines).
    pub primaries: u8,
    /// `transfer_characteristics`: 1 BT.709, 6 BT.601 (the same curve).
    pub transfer: u8,
    /// `matrix_coefficients`: 1 BT.709; 5 BT.470 System B, G and 6 SMPTE 170M, both BT.601's.
    pub matrix: u8,
}

impl StreamColours {
    /// An HD stream's: BT.709, the video format unspecified.
    pub const HD: Self = Self {
        video_format: 5,
        primaries: 1,
        transfer: 1,
        matrix: 1,
    };

    /// A stream of 480 lines: NTSC's video format and SMPTE 170M's primaries, transfer and matrix (BT.601 for 525
    /// lines), as Encore's standard-definition MPEG-2 says them.
    pub const NTSC: Self = Self {
        video_format: 2,
        primaries: 6,
        transfer: 6,
        matrix: 6,
    };

    /// A stream of 576 lines: PAL's video format, BT.470 System B, G's primaries and matrix and BT.601's transfer (BT.601
    /// for 625 lines).
    pub const PAL: Self = Self {
        video_format: 1,
        primaries: 5,
        transfer: 6,
        matrix: 5,
    };

    /// The matrix the pictures are converted by.
    pub(crate) fn conversion(self) -> filmcraft_color::Matrix {
        if self.matrix == 1 {
            filmcraft_color::Matrix::Bt709
        } else {
            filmcraft_color::Matrix::Bt601
        }
    }
}

impl HdOptions {
    /// M6.1215: the colours of the stream: a standard-definition frame's (720 x 480 or 720 x 576)
    /// BT.601's, as Encore's and Adobe's encoders make them and as players take a picture of that size to be when it does not
    /// say; any other's BT.709's (they had been for SD too).
    #[must_use]
    pub fn colours(&self) -> StreamColours {
        match (self.width, self.height) {
            (720, 480) => StreamColours::NTSC,
            (720, 576) => StreamColours::PAL,
            _ => StreamColours::HD,
        }
    }

    /// M6.1313: whether the stream's frames are two fields with the bottom one first where the pictures give no order
    /// of their own (pictures whose two fields are one moment, and a slideshow's, drawn field by field): an NTSC SD
    /// Blu-ray's (720 x 480 interlaced), as Encore codes it (its presets for it say "Lower Field First"; a PAL one's
    /// top field first). An interlaced source of the stream's rate keeps its own order ([`fields_from`]; Encore's makes
    /// a top-first one's fields the other way round, each moved half a line of its field, docs/encore-behavior.md 9.65).
    /// M6.1316: so do the fields made of the pictures of a faster source and the moments of one interlaced at another
    /// rate ([`stream_top_first`]), as Encore's (they had been woven the top field first).
    /// M6.1332: where a preset chooses no other order ([`HdPreset::field_top_first`]).
    #[must_use]
    pub fn bottom_first(&self) -> bool {
        self.has_fields()
            && self
                .preset
                .field_top_first
                .map_or((self.width, self.height) == (720, 480), |top_first| {
                    !top_first
                })
    }
}

/// One coded picture from either encoder, its times counted in frames.
struct Coded {
    data: Vec<u8>,
    pts: i64,
    dts: i64,
    keyframe: bool,
}

impl From<Packet> for Coded {
    fn from(packet: Packet) -> Self {
        Self {
            data: packet.data,
            pts: packet.pts,
            dts: packet.dts,
            keyframe: packet.keyframe,
        }
    }
}

/// M12.40 / M12.44: a hardware video encoder from outside this crate (the system's: the applications register it
/// with [`set_hardware_encoder`], the `platform` crate making it). It takes pictures in its codec's layout
/// ([`HardwareCodec`]) and gives Annex B access units in decoding order, without B pictures.
pub trait HardwareVideo {
    /// Encodes `picture` shown at `pts` (100 ns units): the access units it has ready.
    ///
    /// # Errors
    ///
    /// When the encoder fails.
    fn encode(&mut self, picture: &[u8], pts: i64) -> Result<Vec<HardwarePacket>, String>;

    /// The access units still held back, at the end.
    ///
    /// # Errors
    ///
    /// When the encoder fails.
    fn finish(&mut self) -> Result<Vec<HardwarePacket>, String>;
}

/// One access unit from a [`HardwareVideo`] encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwarePacket {
    /// The access unit, start code prefixed (H.264: with its access unit delimiter; HEVC: the transcode adds the
    /// delimiter and the parameter sets where they are missing).
    pub data: Vec<u8>,
    /// Its presentation time, 100 ns units, as given.
    pub pts: i64,
    /// Whether it starts a GOP.
    pub key: bool,
}

/// The stream a [`HardwareVideo`] encoder makes, and the pictures it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareCodec {
    /// Blu-ray's H.264 (High profile, level 4.1) from NV12 pictures: the luma, then the chroma samples interleaved.
    H264,
    /// HEVC Main 10 (M12.44) from P010 pictures: as NV12, but each sample two bytes, little-endian, its 10 bits at
    /// the top.
    HevcMain10,
}

/// What an HD stream asks of a [`HardwareVideo`] encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardwareConfig {
    /// The stream to make.
    pub codec: HardwareCodec,
    /// Picture width.
    pub width: u32,
    /// Picture height.
    pub height: u32,
    /// Frame rate numerator.
    pub fps_num: u32,
    /// Frame rate denominator.
    pub fps_den: u32,
    /// Average bit rate, bit/s.
    pub bitrate: u32,
    /// Peak bit rate, bit/s.
    pub max_bitrate: u32,
    /// Constant bit rate (the average is the peak).
    pub cbr: bool,
    /// Frames from one key frame to the next.
    pub gop: u32,
    /// Slices a picture (H.264).
    pub slices: u32,
    /// The shape of a pixel (the VUI's sample aspect ratio).
    pub sar: (u32, u32),
    /// M12.51: `Some(top_first)` for an interlaced format's H.264: each frame (its two fields interleaved) coded as
    /// two field pictures, the top one first or not; `None` for progressive frames.
    pub fields: Option<bool>,
    /// M6.1215: the colours the pictures are in, to say in the VUI ([`HdOptions::colours`]).
    pub colours: StreamColours,
}

/// Makes a [`HardwareVideo`] encoder for an HD stream, or says why it cannot.
pub type HardwareFactory = fn(&HardwareConfig) -> Result<Box<dyn HardwareVideo>, String>;

static HARDWARE: std::sync::RwLock<Option<HardwareFactory>> = std::sync::RwLock::new(None);

/// Uses `factory`'s hardware encoders for the HD H.264 (M12.40) and HEVC (M12.44) the transcodes make, or none
/// (`None`, the default): one pass (VBR or CBR; HEVC is always one pass), and a two-pass H.264 as the encoder's one pass
/// and, when its size came out off the target, once more at a corrected average (M12.47); an interlaced format's H.264
/// as fields (M12.51: [`HardwareConfig::fields`], which only some encoders take); a video whose hardware encode cannot
/// start or fails is encoded again on the CPU.
pub fn set_hardware_encoder(factory: Option<HardwareFactory>) {
    if let Ok(mut slot) = HARDWARE.write() {
        *slot = factory;
    }
}

fn hardware_encoder() -> Option<HardwareFactory> {
    HARDWARE.read().ok().and_then(|slot| *slot)
}

static HARDWARE_FRAMES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// M6.1618: says whether the hardware encoder of [`set_hardware_encoder`] takes the processor's pictures as frames (it
/// does until said). On Windows without Media Foundation only NVIDIA's own interface opens: it codes an interlaced
/// format's fields, and the graphics card's own path ([`set_gpu_transcoder`]) makes the sources that it decodes, but
/// the processor encodes the frames of the other videos, several at a time ([`fills_the_computer`]).
pub fn set_hardware_frames(frames: bool) {
    HARDWARE_FRAMES.store(frames, std::sync::atomic::Ordering::Relaxed);
}

fn hardware_frames() -> bool {
    HARDWARE_FRAMES.load(std::sync::atomic::Ordering::Relaxed)
}

/// M6.1423: whether the HD H.264 that the transcodes make is the hardware encoder's ([`set_hardware_encoder`]), which goes
/// further over its average than the CPU's: the disc's size estimate counts it so.
#[must_use]
pub fn encodes_on_hardware() -> bool {
    hardware_encoder().is_some()
}

/// M6.1471: who made the hardware encoder that the processor's frames go to (the system's first, from
/// [`set_hardware_encoder`]'s factory): a short H.264 asks NVIDIA's for more of its target ([`first_hardware_mean`]).
/// An interlaced format's fields go to NVIDIA's own interface whoever made it ([`HardwareConfig::fields`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HardwareMaker {
    /// NVIDIA's (Media Foundation's NVIDIA H.264 Encoder MFT).
    Nvidia,
    /// Another maker's, or one not known.
    #[default]
    Other,
}

static NVIDIA_FRAMES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// M6.1471: says who made the hardware encoder of the processor's frames ([`HardwareMaker`]); another maker's until
/// said.
pub fn set_hardware_maker(maker: HardwareMaker) {
    NVIDIA_FRAMES.store(
        maker == HardwareMaker::Nvidia,
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn hardware_maker() -> HardwareMaker {
    if NVIDIA_FRAMES.load(std::sync::atomic::Ordering::Relaxed) {
        HardwareMaker::Nvidia
    } else {
        HardwareMaker::Other
    }
}

/// What a [`GpuVideo`] codes of the pictures that it decodes, which are numbered from 0 as they are shown: it says each of
/// them, and is told what to code of those that it has. (M6.1166: before, only when the last one was.)
pub trait GpuShows {
    /// The next picture is decoded, which is shown at `time` (100 ns), with the `lines` of it that were wanted
    /// ([`GpuSource::film`]): what is coded now, in this order.
    ///
    /// # Errors
    ///
    /// When what it needs is not there.
    fn decoded(&mut self, time: i64, lines: Vec<u8>) -> Result<Vec<GpuShown>, String>;

    /// There are no more: the rest of what is coded.
    ///
    /// # Errors
    ///
    /// When what it needs is not there.
    fn ended(&mut self) -> Result<Vec<GpuShown>, String>;

    /// The number of the first picture that may still be asked for.
    fn needed(&self) -> u64;
}

/// A picture that a [`GpuVideo`] codes: when (100 ns, in the stream) and which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuShown {
    /// When it is shown in the stream (100 ns).
    pub time: i64,
    /// Which it is.
    pub picture: GpuPicture,
}

/// One of the pictures of a [`GpuVideo`], or what is made of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPicture {
    /// The one of this number.
    Decoded(u64),
    /// M6.1166: the moment of the first or the second field of an interlaced source's frame ([`GpuFilm`]).
    Moment {
        /// The frame's number.
        frame: u64,
        /// Whether it is the second field's.
        is_second: bool,
    },
    /// M6.1166: the lines of one frame's top field and another's bottom one (or the same one's), which are one picture of a
    /// film.
    Fields {
        /// The number of the frame with the top field.
        top: u64,
        /// The number of the one with the bottom field.
        bottom: u64,
    },
}

/// M12.55: a transcode kept on the graphics card, from outside this crate (the platform's: NVIDIA's decoder scales the
/// source's pictures there and its encoder codes them, no picture coming back to the processor). It takes the
/// source's coded access units with their times (100 ns), codes what `shows` wants of the pictures it decodes, and gives the
/// access units it coded, as a [`HardwareVideo`] does.
pub trait GpuVideo {
    /// Takes one access unit (Annex B) shown at `pts`.
    ///
    /// # Errors
    ///
    /// When the decoder or the encoder fails.
    fn push(
        &mut self,
        unit: &[u8],
        pts: i64,
        shows: &mut dyn GpuShows,
    ) -> Result<Vec<HardwarePacket>, String>;

    /// The pictures held back and the last access units, at the end.
    ///
    /// # Errors
    ///
    /// When the decoder or the encoder fails.
    fn finish(&mut self, shows: &mut dyn GpuShows) -> Result<Vec<HardwarePacket>, String>;
}

/// The coding of the source a [`GpuVideo`] decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuSourceCodec {
    /// H.264.
    H264,
    /// HEVC.
    Hevc,
}

/// M12.58: a source's colours as a table the card interpolates (the processor's path's conversion through RGB at a
/// grid of Y'CbCr code values, `crate::colour_table`).
#[derive(Debug, Clone, PartialEq)]
pub struct GpuColours {
    /// The source's bits a sample (8 to 10).
    pub bits: u32,
    /// The grid's points along each axis.
    pub points: u32,
    /// For each point (Y' slowest, Cr fastest), its Y'CbCr in the stream's colours at 16–235 (BT.709's, M6.1215 an SD
    /// stream's BT.601's): `points`³ x 3 values.
    pub table: Vec<f32>,
}

/// What a [`GpuVideo`] decodes and where its pictures go in the stream's frame (M12.56).
#[derive(Debug, Clone, PartialEq)]
pub struct GpuSource {
    /// The source's coding.
    pub codec: GpuSourceCodec,
    /// The size its pictures are shown at, as the other paths take them (turned, when they are): a stream whose
    /// decoder shows another size (cropped otherwise) is refused.
    pub shown: (u32, u32),
    /// The rectangle of the frame its pictures are scaled into: left, top, width and height, each even; the rest is
    /// black (the bands of a picture of another shape).
    pub area: [u32; 4],
    /// M12.57: how its pictures are turned to be shown: a, b, c, d of the matrix taking a coded sample (x, y) to
    /// (a x + c y, b x + d y), each -1, 0 or 1 (an MP4 track's; `[1, 0, 0, 1]`: not turned).
    pub turn: [i32; 4],
    /// M12.58: the table that converts its colours (HDR, BT.2020; M6.1215: for an SD stream, BT.709 and full range too), or
    /// none (already in the stream's colours at 16–235).
    pub colours: Option<GpuColours>,
    /// M12.60: an interlaced source whose two fields stay apart in the frames coded as fields (the same lines, the
    /// same rate, [`fields_from`]): decoded woven and scaled across only. M12.69: with [`GpuSource::moments`], at
    /// another height too: each frame's lines woven from the moments of its two fields.
    pub fields: bool,
    /// M6.785: a progressive source of another rate than the frames coded, each frame woven of two of its pictures, or
    /// (M6.955) both its fields from one ([`FieldsFrom::Frames`]): what [`GpuShows`] wants are its fields' pictures then, a
    /// frame's time once for each of its fields, the top one's first. M6.956: with [`GpuSource::moments`], an interlaced
    /// source of another rate, its moments woven so ([`FieldsFrom::Moments`]).
    pub pairs: bool,
    /// M12.69: an interlaced source made the moments of its fields on the card, as the processor's path makes them
    /// ([`crate::deinterlace`]): each moment a picture at its own time (the second field's half a frame after the
    /// frame's), or with [`GpuSource::fields`] the two woven into one frame.
    pub moments: Option<GpuMoments>,
    /// M12.70: how its pictures (or their fields' moments), turned and converted before, are scaled into
    /// [`GpuSource::area`] as the processor's path scales them; none: they have the area's size, or (an odd size) the
    /// decoder scales them.
    pub scale: Option<GpuScale>,
    /// M6.1166: a film is looked for in the pictures, which are chosen by how they differ.
    pub film: Option<GpuFilm>,
}

/// M6.1166: what a [`GpuVideo`] gives back of each picture that it decodes, for a film to be found in them: lines of its
/// luma as decoded, at their whole width, one after another. With [`GpuSource::moments`] its pictures are the source's frames
/// as they are, of which [`GpuPicture::Moment`] and [`GpuPicture::Fields`] are made when they are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuFilm {
    /// The first line's number.
    pub first: u32,
    /// How many lines each is from the one before (not 0).
    pub apart: u32,
}

/// M12.69: the weights the card's scaler gives each output sample's source samples along an axis, the same number for
/// each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuTaps {
    /// The weights of each output sample.
    pub count: u32,
    /// Each output sample's first source sample.
    pub first: Vec<u32>,
    /// `count` weights for each output sample in turn (1 << 14 in all a sample).
    pub weights: Vec<i32>,
}

/// M12.69: how an interlaced source's frames are made the moments of their fields on the card ([`GpuSource::moments`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuMoments {
    /// Whether the top field comes first in time.
    pub top_first: bool,
    /// Half a frame of the source (100 ns): how long after the frame's time its second field's moment is.
    pub half: i64,
    /// The time (100 ns) the pictures wanted start at.
    pub from: i64,
}

/// M12.69 / M12.70: how a source's pictures are scaled on the card ([`GpuSource::scale`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuScale {
    /// How the luma is scaled from the source's size to the pictures' in the frame: across and down.
    pub luma: [GpuTaps; 2],
    /// How the chroma is scaled (half the luma's size each way): across and down.
    pub chroma: [GpuTaps; 2],
}

impl GpuScale {
    /// Pictures of `shown`'s size scaled to `area`'s with the filters the processor's path takes under "Use Maximum
    /// Render Quality": a progressive picture's, or with `fields` those of a frame whose lines are its fields' (M6.767).
    /// `None`: a size the scaler does not take (an odd one).
    #[must_use]
    pub fn new(shown: (u32, u32), area: (u32, u32), fields: bool) -> Option<Self> {
        let sizes = [shown.0, shown.1, area.0, area.1];
        if !sizes.iter().all(|size| size.is_multiple_of(2)) {
            return None;
        }
        let shrink = if fields { Shrink::Whole } else { Shrink::Sharp };
        let taps = |source: u32, out: u32, samples: Samples| {
            crate::resample::tap_table(
                usize::try_from(source).ok()?,
                usize::try_from(out).ok()?,
                samples,
                shrink,
            )
        };
        let pixels = Samples::Pixels;
        Some(Self {
            luma: [
                taps(shown.0, area.0, pixels)?,
                taps(shown.1, area.1, pixels)?,
            ],
            chroma: [
                taps(shown.0 / 2, area.0 / 2, Samples::Chroma)?,
                taps(shown.1 / 2, area.1 / 2, pixels)?,
            ],
        })
    }
}

/// M12.69 / M12.70: the processor's path's scaling of a picture (its Y', Cb and Cr planes, 8-bit 4:2:0, `shown` large)
/// to `area`'s size: what the card's kernels are checked against (crates/platform). `fields` as for [`GpuScale::new`].
#[doc(hidden)]
#[must_use]
pub fn reference_picture(
    [y, u, v]: [&[u8]; 3],
    shown: (usize, usize),
    area: (usize, usize),
    fields: bool,
) -> Option<[Vec<u8>; 3]> {
    let shrink = if fields { Shrink::Whole } else { Shrink::Sharp };
    let scaled = |plane: &[u8], (sw, sh): (usize, usize), (w, h): (usize, usize), samples| {
        let mut out = vec![0; w.checked_mul(h)?];
        crate::resample::scale_plane_filtered(
            plane,
            (sw, sh),
            &mut out,
            w,
            (0, 0, w, h),
            (samples, crate::resample::Enlarge::Lanczos, shrink),
        )?;
        Some(out)
    };
    let half = |(w, h): (usize, usize)| (w / 2, h / 2);
    Some([
        scaled(y, shown, area, Samples::Pixels)?,
        scaled(u, half(shown), half(area), Samples::Chroma)?,
        scaled(v, half(shown), half(area), Samples::Chroma)?,
    ])
}

/// M12.69: the processor's path's moment of a field of an interlaced picture (`frames`: the frame before it, it and the
/// one after it, each its Y', Cb and Cr planes, 8-bit 4:2:0, `shown` large), its second field's or its first's
/// (`second`), scaled to `area`'s size ([`reference_picture`], `fields` as there): what the card's kernels are checked
/// against (crates/platform).
#[doc(hidden)]
#[must_use]
pub fn reference_moment(
    frames: [Option<[&[u8]; 3]>; 3],
    shown: (usize, usize),
    (top_first, second): (bool, bool),
    area: (usize, usize),
    fields: bool,
) -> Option<[Vec<u8>; 3]> {
    let picture = |[y, u, v]: [&[u8]; 3]| PlanePicture {
        y: Cow::Owned(y.to_vec()),
        u: Cow::Owned(u.to_vec()),
        v: Cow::Owned(v.to_vec()),
        width: shown.0,
        height: shown.1,
    };
    let [before, now, after] = frames.map(|frame| frame.map(picture));
    let keep_top = top_first != second;
    let moment = crate::deinterlace::one_field(
        &now?,
        (keep_top, !second),
        [before.as_ref(), after.as_ref()],
    );
    reference_picture([&moment.y, &moment.u, &moment.v], shown, area, fields)
}

/// Makes a [`GpuVideo`] for a source and an HD stream (H.264, as frames or, M12.56, as fields), or says why it
/// cannot.
pub type GpuFactory = fn(&GpuSource, &HardwareConfig) -> Result<Box<dyn GpuVideo>, String>;

static GPU: std::sync::RwLock<Option<GpuFactory>> = std::sync::RwLock::new(None);

/// M12.55: makes the HD H.264 of the sources it takes on the graphics card with `factory`, or not (`None`, the
/// default): H.264 or HEVC in an MP4 / QuickTime or Matroska file or (M12.59) a transport stream, progressive, its pictures BT.709 at 16–235
/// ([`gpu_pass`]); M12.56: at another frame rate too, of another shape (with black bands), into an interlaced format
/// (each frame as its two fields); M12.60 / M12.69: interlaced too (its fields kept apart, or made the moments of its
/// fields there). Any other source, or one whose transcode there cannot start or fails, goes the hardware encoder's
/// way ([`set_hardware_encoder`]) or the CPU's.
pub fn set_gpu_transcoder(factory: Option<GpuFactory>) {
    if let Ok(mut slot) = GPU.write() {
        *slot = factory;
    }
}

fn gpu_transcoder() -> Option<GpuFactory> {
    GPU.read().ok().and_then(|slot| *slot)
}

/// M12.47: the average a hardware encoder's second pass asks for, or none (the first pass is kept). A hardware
/// encoder takes no new bit rate while it encodes (NVIDIA's says yes and carries on at the first), and given one
/// quantiser a GOP from a first pass's sizes, it came out larger and worse than its own rate control (ADR 0002). So
/// the two passes are its one pass twice: the second at the first's average `first_mean` times how far the first's
/// size (`written`) came from the target (`target`, bytes), within a half and one and a half times, under nine
/// tenths of the peak `max` (bit/s). There is a second pass when the first went over (M6.1425: by more than a
/// hundredth, [`over_pass_mean`]) or between 2 % and 30 % under (room for a better picture); further under, the
/// video needs no more (an easy picture takes what it takes) and the first pass is kept. M6.1458: an average made
/// lower is not held under nine tenths of the peak, only a raised one.
fn second_pass_mean(first_mean: u32, max: u32, target: u64, written: u64) -> Option<u32> {
    if let Some(lower) = over_pass_mean(first_mean, target, written) {
        return Some(lower);
    }
    if written == 0 || target == 0 {
        return None;
    }
    let ratio = target as f64 / written as f64;
    if ratio <= 1.02 || ratio >= 1.0 / 0.7 {
        return None;
    }
    // M6.1458: an average nine tenths of the peak keeps under can be no higher than the first's (a target near its
    // peak): the first pass is kept, not made again lower.
    let raised = corrected_mean(first_mean, max, ratio);
    (raised > first_mean).then_some(raised)
}

/// M6.1425: how far over its target a hardware encoder's H.264 is kept: further, it is encoded again lower
/// ([`over_pass_mean`]). NVIDIA's one pass came out 2 % to 16 % over in 12 seconds (its first IDR picture 21 times an
/// average picture, at a quantiser 11 under the pictures after it; after a cut to harder pictures up to 1.7 times the
/// average for seconds), and a two-pass one within 2 % over was kept. M6.1761: a constant rate's too ([`transcode_part`]).
const OVER_KEPT: f64 = 1.01;

/// M6.1425: the share of the corrected average a pass made again for being over asks for: the encoder answers an
/// average in steps (3 % to 4 % of its stream: 98 % of the average gave the same stream as all of it), so a pass at
/// just the correction could come out the same.
const OVER_AIM: f64 = 0.99;

/// M6.1425: the average a hardware encoder's H.264 is encoded again at for coming out over its target, or none: when
/// its `written` bytes are more than [`OVER_KEPT`] of the target's (`target`, bytes), its average `mean` times how far
/// it came over, a hundredth less ([`OVER_AIM`]), at least half of it. M6.1458: not held under nine tenths of the
/// peak, as a raised average is ([`corrected_mean`]): a target at its peak (a quality preset's, as Encore's Maximum
/// Quality H.264 at 35 Mbit/s and a peak of 35, or an asset's rate without a peak of its own) was made again at nine
/// tenths of the peak, and NVIDIA's streams 1.5 % to 4.7 % over came out 4 % to 18 % under.
fn over_pass_mean(mean: u32, target: u64, written: u64) -> Option<u32> {
    if written == 0 || target == 0 || written as f64 <= target as f64 * OVER_KEPT {
        return None;
    }
    let ratio = target as f64 / written as f64 * OVER_AIM;
    // `as` saturates; the value is within u32's range (no more than `mean`).
    Some((f64::from(mean) * ratio.clamp(0.5, 1.0)).max(1.0) as u32)
}

/// `mean` (bit/s) times `ratio` within a half and one and a half times, under nine tenths of the peak `max`.
fn corrected_mean(mean: u32, max: u32, ratio: f64) -> u32 {
    let mean = f64::from(mean) * ratio.clamp(0.5, 1.5);
    let ceiling = f64::from(max) * 0.9;
    // `as` saturates; the value is within u32's range.
    mean.min(ceiling).max(1.0) as u32
}

/// The hardware encoder's settings for `options`: the CPU's GOP, slices and pixel shape; the target as the average (a
/// pass asks for its own: [`first_hardware_mean`], a later pass's correction, the graphics card's target).
fn hardware_config(
    options: &HdOptions,
    codec: HardwareCodec,
    kept: Option<bool>,
) -> HardwareConfig {
    let cbr = options.mode == crate::RateMode::Cbr;
    let target = options.target_kbps.saturating_mul(1000);
    HardwareConfig {
        codec,
        width: options.width,
        height: options.height,
        fps_num: options.fps_num,
        fps_den: options.fps_den,
        bitrate: target,
        max_bitrate: if cbr {
            target
        } else {
            options.max_kbps.saturating_mul(1000)
        },
        cbr,
        gop: keyint(options),
        slices: match codec {
            HardwareCodec::H264 => 4,
            HardwareCodec::HevcMain10 => 1,
        },
        sar: stream_sample_aspect(options.width, options.height, options.wide),
        fields: hardware_fields(options, codec, kept),
        colours: options.colours(),
    }
}

/// M6.1429: from how long (seconds) an H.264 made of the processor's pictures on a hardware encoder asks for
/// [`LONG_ASK_PERCENT`] of its target in its first pass, not nine tenths ([`first_hardware_mean`]). Measured on
/// NVIDIA's (Media Foundation's encoder for frames, NVENC for fields; natural pictures that cut to harder ones, and
/// noise): at nine tenths, 7 % to 12 % under the target from 36 seconds to 180; at 97 %, 4.5 % under to 0.1 % over,
/// none made again; at 24 seconds, one in five came out 8 % over at 97 % (it ends in hard pictures after a cut), none
/// at 90 %.
const LONG_FROM: f64 = 36.0;

/// M6.1429: the share of its target (percent) the first pass of a long H.264 ([`LONG_FROM`]) asks for. All of it came
/// out up to 3.4 % over and was made again in seven of fourteen from 36 seconds to 180 (twice the time): the encoder's
/// rate lags behind cuts to harder pictures, not only after its first IDR picture, and in 1080i and 720p stayed 2.2 %
/// to 2.6 % over at 180 seconds. 98 % still came out over by more than a hundredth in two of eight.
const LONG_ASK_PERCENT: u32 = 97;

/// M6.1471: from how long (seconds) an H.264 on NVIDIA's encoder (of frames: [`HardwareMaker`]; an interlaced format's
/// fields go to NVIDIA's own interface) asks for [`LONG_ASK_PERCENT`] of its target, not from [`LONG_FROM`]. Measured
/// (1080p and 720p on Media Foundation's encoder, 1080i as fields; noise, grain, natural pictures that cut to harder
/// ones; 8 to 35 Mbit/s): at nine tenths, from 5 seconds to 36, 13 % under the target to 0.7 % over, 4.3 % to 10 %
/// under on average; at 97 %, 8.2 % under to 0.9 % over, 0.4 % to 1.9 % under on average (1080i of 24 seconds 4.6 %),
/// with a third more passes (made again lower when it comes out over, [`over_pass_mean`]). Shorter, a pass a little
/// lower can make the same stream (its first IDR picture is a large part of it): at 97 %, 3 seconds ended up to 1.8 %
/// over in 1080p and 720p, and 2 seconds of 1080p at its peak 2.7 % and 6.2 %.
const NVIDIA_FROM: f64 = 5.0;

/// The average (bit/s) the first pass of `frames` of `options`'s video asks a hardware encoder for, of the processor's
/// pictures ([`first_mean_on`] the maker of the one for frames, [`set_hardware_maker`]).
fn first_hardware_mean(options: &HdOptions, codec: HardwareCodec, frames: u64) -> u32 {
    first_mean_on(options, codec, frames, hardware_maker())
}

/// The average (bit/s) the first pass of `frames` of `options`'s video asks a hardware encoder of frames by `maker`
/// for: the target at a constant rate; otherwise 90 % of it (a hardware encoder overshot it by about a tenth on
/// detailed pictures, M12.39), and [`LONG_ASK_PERCENT`] of it for an H.264 [`LONG_FROM`] long or longer (M6.1429), or
/// shorter on NVIDIA's encoder from [`NVIDIA_FROM`] (M6.1471, [`nvidia_short`]), which is made again lower when it
/// comes out over (M6.1425, [`over_pass_mean`]). HEVC, made once, keeps 90 %. The graphics card's own path asks for the
/// target ([`gpu_config`]).
fn first_mean_on(
    options: &HdOptions,
    codec: HardwareCodec,
    frames: u64,
    maker: HardwareMaker,
) -> u32 {
    let target = options.target_kbps.saturating_mul(1000);
    if options.mode == crate::RateMode::Cbr {
        return target;
    }
    let long = seconds_of(options, frames) >= LONG_FROM;
    if codec == HardwareCodec::H264 && (long || nvidia_short(options, codec, frames, maker)) {
        target / 100 * LONG_ASK_PERCENT
    } else {
        target / 10 * 9
    }
}

/// The seconds `frames` of `options`' video last (none without a frame rate).
fn seconds_of(options: &HdOptions, frames: u64) -> f64 {
    frames as f64 * f64::from(options.fps_den) / f64::from(options.fps_num.max(1))
}

/// M6.1471: whether `frames` of `options`' video is an H.264 at a variable rate from [`NVIDIA_FROM`] to [`LONG_FROM`]
/// on NVIDIA's encoder (of frames by `maker`, or as fields, which go to NVIDIA's own interface). Its first pass asks
/// for [`LONG_ASK_PERCENT`] of the target ([`first_mean_on`]), a target at its peak takes its peak down with the
/// average asked ([`config_at_mean`]), and a pass made again for coming out over asks for no less than nine tenths of
/// the target, what the first pass asked before ([`later_passes`]).
fn nvidia_short(
    options: &HdOptions,
    codec: HardwareCodec,
    frames: u64,
    maker: HardwareMaker,
) -> bool {
    codec == HardwareCodec::H264
        && options.mode != crate::RateMode::Cbr
        && (maker == HardwareMaker::Nvidia || options.interlaced)
        && (NVIDIA_FROM..LONG_FROM).contains(&seconds_of(options, frames))
}

/// M6.1471: `config` at the average `mean` (bit/s); with `lower_peak` ([`nvidia_short`]), a target at its peak asked
/// for less takes its peak down with it, as the graphics card's does (M6.1458, [`gpu_config`]). Under its peak at a
/// variable rate, NVIDIA's encoder of frames came out far under: Maximum Quality's 35 Mbit/s with its peak of 35, asked
/// for 97 %, 18 % under in 5 seconds of strong noise, 12 % in 12 and 5.2 % in 24 (1080i 12 % in 5), and 12 Mbit/s with
/// its peak of 12 stayed 2.6 % over in 5 seconds when made again twice; with the peak down, 2.0 % under to 0.2 % over,
/// and 0.5 % over once made again. Other pictures at their peak came out 2.5 % under to 0.4 % over (with the peak kept,
/// 7.4 % under to 0.9 % over), made again less often.
fn config_at_mean(mut config: HardwareConfig, mean: u32, lower_peak: bool) -> HardwareConfig {
    if lower_peak && !config.cbr && mean < config.bitrate && config.bitrate >= config.max_bitrate {
        config.max_bitrate = mean;
    }
    // M6.1761: a constant rate's peak is its average, made again lower too (its decoder buffer one second of it).
    if config.cbr {
        config.max_bitrate = mean;
    }
    config.bitrate = mean;
    config
}

/// M12.51: an interlaced format's H.264 is coded as fields, the top one first unless the source keeps its bottom field
/// first ([`fields_from`], as the CPU's encoder marks it). M6.1313: where the source gives no order, an NTSC SD
/// Blu-ray's the bottom one first ([`HdOptions::bottom_first`]).
fn hardware_fields(options: &HdOptions, codec: HardwareCodec, kept: Option<bool>) -> Option<bool> {
    (codec == HardwareCodec::H264 && options.interlaced)
        .then_some(kept.unwrap_or(!options.bottom_first()))
}

/// A hardware encoder at work and where it is: one frame in 100 ns units, and the pictures given out so far; for
/// HEVC (M12.44) the last parameter sets it gave (Annex B), to repeat before an IDR picture without them.
struct HardwareState {
    encoder: Box<dyn HardwareVideo>,
    codec: HardwareCodec,
    frame: i64,
    given: i64,
    last_pts: Option<i64>,
    sets: Vec<u8>,
}

impl HardwareState {
    /// `packets` as coded units in frames, decoded in the order they come (no B pictures: each as shown).
    fn coded(&mut self, packets: Vec<HardwarePacket>) -> Result<Vec<Coded>, TranscodeError> {
        packets
            .into_iter()
            .map(|packet| {
                let pts = packet
                    .pts
                    .checked_add(self.frame / 2)
                    .and_then(|time| time.checked_div(self.frame))
                    .ok_or_else(|| TranscodeError::Encode("a hardware picture time".to_string()))?;
                if self.last_pts.is_some_and(|last| pts <= last) {
                    return Err(TranscodeError::Encode(
                        "the hardware encoder reordered the pictures".to_string(),
                    ));
                }
                self.last_pts = Some(pts);
                self.given = self.given.saturating_add(1);
                let data = match self.codec {
                    HardwareCodec::H264 => packet.data,
                    HardwareCodec::HevcMain10 => {
                        hevc_hardware_unit(&packet.data, packet.key, &mut self.sets)?
                    }
                };
                Ok(Coded {
                    data,
                    pts,
                    dts: pts,
                    keyframe: packet.key,
                })
            })
            .collect()
    }
}

/// `planes` as one NV12 picture `width` x `height`.
fn nv12_of(planes: &YuvPlanes, (width, height): (usize, usize)) -> Result<Vec<u8>, TranscodeError> {
    let wrong =
        || TranscodeError::Encode("a picture the wrong size for the hardware encoder".to_string());
    let luma = width.checked_mul(height).ok_or_else(wrong)?;
    let half = width / 2;
    // M6.575: the buffer made at its size and filled row by row (pushing a byte at a time took a millisecond a
    // 1080 picture, on the thread that feeds the hardware encoder).
    let mut nv12 = vec![0u8; luma.saturating_add(width.saturating_mul(height / 2))];
    let (y_out, uv_out) = nv12.split_at_mut(luma);
    for (row, out) in y_out.chunks_exact_mut(width.max(1)).enumerate() {
        let start = row.checked_mul(planes.y_stride).ok_or_else(wrong)?;
        out.copy_from_slice(
            planes
                .y
                .get(start..start.checked_add(width).ok_or_else(wrong)?)
                .ok_or_else(wrong)?,
        );
    }
    for (row, out) in uv_out.chunks_exact_mut(width.max(1)).enumerate() {
        let start = row.checked_mul(planes.uv_stride).ok_or_else(wrong)?;
        let end = start.checked_add(half).ok_or_else(wrong)?;
        let (u, v) = (
            planes.u.get(start..end).ok_or_else(wrong)?,
            planes.v.get(start..end).ok_or_else(wrong)?,
        );
        for (([first, second], cb), cr) in out.as_chunks_mut::<2>().0.iter_mut().zip(u).zip(v) {
            *first = *cb;
            *second = *cr;
        }
    }
    Ok(nv12)
}

/// The encoder of an HD stream: H.264, or MPEG-2 for the interlaced formats (with what each picture took, for a
/// first pass of two), or (M12.40) a hardware H.264 encoder.
enum HdEncoder {
    H264(Box<Encoder>),
    /// M12.43: the encoder, and its parameter sets as Annex B (VPS, SPS, PPS). Only with the `hevc` feature (M12.45).
    #[cfg(feature = "hevc")]
    Hevc(Box<craft_video::hevc::Encoder>, Vec<u8>),
    Hardware(HardwareState),
    Mpeg2(
        Box<disccraft_mpeg2venc::encoder::Encoder>,
        Vec<disccraft_mpeg2venc::encoder::PictureStats>,
        Box<HdGops>,
    ),
}

/// M6.759: where an HD MPEG-2 encode starts its GOPs, all closed: every `gop_size` frames, and on a new scene's first
/// frame ([`disccraft_mpeg2venc::encoder::SceneCuts`], as a DVD's since M6.758), the count starting again there.
struct HdGops {
    planner: crate::picture::GopPlanner,
    cuts: disccraft_mpeg2venc::encoder::SceneCuts,
}

impl HdGops {
    fn new(gop_size: u16) -> Self {
        Self::starting(gop_size, &[])
    }

    /// M6.802: with GOPs on the frames `starts` too.
    fn starting(gop_size: u16, starts: &[u64]) -> Self {
        let gop = u64::from(gop_size.max(1));
        Self {
            planner: crate::picture::GopPlanner::new(gop, gop, starts),
            cuts: disccraft_mpeg2venc::encoder::SceneCuts::new(),
        }
    }

    /// How `frame`, number `index` (each asked for in order, from 0), starts a GOP, and what was seen of it to tell.
    fn starts(
        &mut self,
        index: u64,
        frame: &disccraft_mpeg2venc::Frame420,
    ) -> (
        disccraft_mpeg2venc::encoder::GopStart,
        disccraft_mpeg2venc::encoder::Look,
    ) {
        use disccraft_mpeg2venc::encoder::GopStart;
        let look = self.cuts.look(frame);
        let start = match self.planner.starts(index, look.new_scene) {
            GopStart::Continue => GopStart::Continue,
            GopStart::Open | GopStart::Closed => GopStart::Closed,
        };
        (start, look)
    }
}

/// What a one-pass VBR measured of every frame before coding them ([`scan_range`]): MPEG-2's (M6.741), with the
/// coded size its frames are made at and where its GOPs start (M6.759), or H.264's (M6.751).
enum HdScan {
    Mpeg2(
        Box<disccraft_mpeg2venc::encoder::Scan>,
        (u16, u16),
        Box<HdGops>,
    ),
    H264(Box<craft_video::h264::FrameScan>),
}

impl HdScan {
    /// An empty scan for the encoder of `options` (`fields`: as [`HdEncoder::with_pass`]).
    fn new(options: &HdOptions, fields: Option<bool>) -> Result<Self, TranscodeError> {
        match options.codec {
            HdCodec::H264 => craft_video::h264::FrameScan::new(&h264_config(options, fields))
                .map(|scan| Self::H264(Box::new(scan)))
                .map_err(|error| TranscodeError::Encode(error.to_string())),
            HdCodec::Mpeg2 => {
                let (config, _) = mpeg2_config(options)?;
                Ok(Self::Mpeg2(
                    Box::new(disccraft_mpeg2venc::encoder::Scan::new()),
                    config.format.coded_size(config.standard),
                    Box::new(HdGops::new(config.gop_size)),
                ))
            }
            HdCodec::Hevc => Err(TranscodeError::Encode(
                "HEVC is coded without a scan".to_string(),
            )),
        }
    }

    /// MPEG-2's scan (M6.760: one read from a file instead of made).
    fn kept(
        options: &HdOptions,
        scan: disccraft_mpeg2venc::encoder::Scan,
    ) -> Result<Self, TranscodeError> {
        let (config, _) = mpeg2_config(options)?;
        Ok(Self::Mpeg2(
            Box::new(scan),
            config.format.coded_size(config.standard),
            Box::new(HdGops::new(config.gop_size)),
        ))
    }

    /// Measures frame `index`, made as the encoder will be given it.
    fn push(&mut self, planes: &YuvPlanes, index: u64) -> Result<(), TranscodeError> {
        match self {
            Self::Mpeg2(scan, coded, gops) => {
                // M6.744: the GOPs the encode starts (M6.759: [`HdGops`]), all closed.
                let frame = mpeg2_frame(planes, *coded)?;
                let (start, look) = gops.starts(index, &frame);
                scan.push_look(&look, start);
                Ok(())
            }
            Self::H264(scan) => scan
                .push(&planes.frame())
                .map_err(|error| TranscodeError::Encode(error.to_string())),
        }
    }
}

/// Which pass of a two-pass encode an [`HdEncoder`] makes (M6.328).
enum HdPass {
    /// The only one.
    Single,
    /// The first of two: it measures the pictures; what it writes is not kept.
    First,
    /// The second, from what the first measured.
    Second(HdStats),
}

/// What a first pass measured.
enum HdStats {
    H264(PassStats),
    Mpeg2(Vec<disccraft_mpeg2venc::encoder::PictureStats>),
}

/// What a part's pictures encoded again are to look like: another encode of them (MPEG-2's two passes).
#[derive(Debug, Clone, Copy)]
enum Like<'a> {
    /// M6.1250: the bytes an I, a P and a B picture took in it on average ([`HdPart::like`]).
    Sizes([u32; 3]),
    /// M6.1260: each of its pictures ([`HdPart::like_pictures`]).
    Pictures(&'a [disccraft_mpeg2venc::encoder::PictureStats]),
}

/// The pictures of a Blu-ray's MPEG-2 GOP of `second` pictures a second (M6.889): an I picture and as many B B P groups as
/// stay under a second, the longest a Blu-ray's GOP may be (the GOPs are closed: each ends with a P picture). Against half a
/// second, as on a DVD, VMAF rose by 0.56 at 18 Mbit/s and 0.25 at 28 on average over seven 1080p clips (at most 0.91), and
/// by 0.37 and 0.32 on a 1080i one.
#[must_use]
pub fn mpeg2_gop(second: u32) -> u32 {
    (second.saturating_sub(2) / 3)
        .saturating_mul(3)
        .saturating_add(1)
}

/// The most that SD MPEG-2 takes, kilobits a second: a DVD's (M6.1414).
const SD_MPEG2_MOST_KBPS: u32 = 9_800;

/// The MPEG-2 encoder's settings for `options`, and the rate of a progressive sequence: 1920 x 1080, or (M6.393)
/// HDV's 1440 x 1080, as 59.94i / 50i (29.97 or 25 frames a second) or (M10.39) progressive at 23.976 or 24, and
/// 1280 x 720 progressive at 23.976, 24, 50 or 59.94.
/// M6.1414: 720 x 480 as 59.94i and 720 x 576 as 50i too, an SD title of an HD disc.
fn mpeg2_config(
    options: &HdOptions,
) -> Result<
    (
        disccraft_mpeg2venc::encoder::EncoderConfig,
        Option<disccraft_mpeg2venc::encoder::FrameRate>,
    ),
    TranscodeError,
> {
    use disccraft_mpeg2venc::encoder::{Format, FrameRate};
    let unsupported = || {
        TranscodeError::Unsupported(
            "MPEG-2 for a Blu-ray is 1080 lines as 59.94i, 50i, 23.976p or 24p, 720 lines as 23.976p, 24p, 50p or \
             59.94p, 720 x 480 as 59.94i or 720 x 576 as 50i"
                .to_string(),
        )
    };
    let rate = FrameRate::of(options.fps_num, options.fps_den).ok_or_else(unsupported)?;
    let (format, progressive) = match (options.width, options.height, rate) {
        (1920 | 1440, 1080, FrameRate::Fps29_97 | FrameRate::Fps25) => (Format::Hd1080, None),
        (1920 | 1440, 1080, FrameRate::Fps23_976 | FrameRate::Fps24) => {
            (Format::Hd1080, Some(rate))
        }
        (
            1280,
            720,
            FrameRate::Fps23_976 | FrameRate::Fps24 | FrameRate::Fps50 | FrameRate::Fps59_94,
        ) => (Format::Hd720, Some(rate)),
        // M6.1414: an SD title of an HD disc, as a DVD's.
        (720, 480, FrameRate::Fps29_97) | (720, 576, FrameRate::Fps25) => (Format::Sd, None),
        _ => return Err(unsupported()),
    };
    let format = if options.width == 1440 {
        Format::Hd1440
    } else {
        format
    };
    let standard = if matches!(rate, FrameRate::Fps25 | FrameRate::Fps50) {
        disccraft_mpeg2venc::Standard::Pal
    } else {
        disccraft_mpeg2venc::Standard::Ntsc
    };
    let nominal = match progressive {
        Some(rate) => rate.nominal(),
        None if standard == disccraft_mpeg2venc::Standard::Ntsc => 30,
        None => 25,
    };
    // M6.1328: an asset's own N, no longer than a Blu-ray takes (a second).
    let gop = match options.preset.gop.n {
        Some(n) => u32::from(n.max(1)).min(bd_most_gop(options)),
        None => mpeg2_gop(nominal),
    };
    let gop_size = u16::try_from(gop).unwrap_or(22);
    // (An asset's own rate for an HD title may be more than an SD one takes.)
    let most = |kbps: u32| match format {
        Format::Sd => kbps.min(SD_MPEG2_MOST_KBPS),
        _ => kbps,
    };
    let bitrate = most(options.target_kbps).saturating_mul(1000);
    let config = disccraft_mpeg2venc::encoder::EncoderConfig {
        standard,
        gop_size,
        bitrate,
        // CBR: the target is also the peak.
        max_bitrate: if options.mode == crate::RateMode::Cbr {
            bitrate
        } else {
            most(options.max_kbps).saturating_mul(1000)
        },
        // (HD is 16:9 whatever this says.)
        wide: options.wide,
        format,
        pulldown: false,
    };
    Ok((config, progressive))
}

/// The MPEG-2 encoder for `options` ([`mpeg2_config`]): a progressive sequence at a progressive format's rate.
fn mpeg2_encoder(
    options: &HdOptions,
) -> Result<disccraft_mpeg2venc::encoder::Encoder, TranscodeError> {
    let (config, progressive) = mpeg2_config(options)?;
    let mut encoder = disccraft_mpeg2venc::encoder::Encoder::new(config)
        .map_err(|error| TranscodeError::Encode(error.to_string()))?;
    if let Some(rate) = progressive {
        encoder
            .set_progressive(rate)
            .map_err(|error| TranscodeError::Encode(error.to_string()))?;
    }
    Ok(encoder)
}

/// `planes` (1920 x 1080) as the MPEG-2 encoder's frame of the coded size (1920 x 1088): the last line repeated
/// below the picture, which codes to almost nothing.
fn mpeg2_frame(
    planes: &YuvPlanes,
    coded: (u16, u16),
) -> Result<disccraft_mpeg2venc::Frame420, TranscodeError> {
    let pad = |plane: &[u8], stride: usize, width: usize, height: usize| -> Option<Vec<u8>> {
        if stride == 0 || width > stride {
            return None;
        }
        let mut out = Vec::with_capacity(width.checked_mul(height)?);
        let rows = plane.len() / stride;
        for row in 0..height {
            let from = row.min(rows.checked_sub(1)?).checked_mul(stride)?;
            out.extend_from_slice(plane.get(from..from.checked_add(width)?)?);
        }
        Some(out)
    };
    let (width, height) = (usize::from(coded.0), usize::from(coded.1));
    let planes = (|| {
        Some((
            pad(&planes.y, planes.y_stride, width, height)?,
            pad(&planes.u, planes.uv_stride, width / 2, height / 2)?,
            pad(&planes.v, planes.uv_stride, width / 2, height / 2)?,
        ))
    })();
    let (y, cb, cr) =
        planes.ok_or_else(|| TranscodeError::Unsupported("picture too small".to_string()))?;
    Ok(disccraft_mpeg2venc::Frame420 {
        width: coded.0,
        height: coded.1,
        y,
        cb,
        cr,
    })
}

impl HdEncoder {
    fn new(options: &HdOptions) -> Result<Self, TranscodeError> {
        Self::with_pass(options, (HdPass::Single, None), None)
    }

    /// The registered hardware encoder for a video's H.264 (M12.40; M12.51 an interlaced format's as fields, `kept`
    /// saying which comes first) or HEVC (M12.44) in one pass; `None` when there is none, the stream is not one it
    /// makes, or it cannot start.
    fn hardware(
        options: &HdOptions,
        (pass, frames): (&HdPass, u64),
        kept: Option<bool>,
    ) -> Option<Self> {
        let factory = hardware_encoder()?;
        let codec = match options.codec {
            HdCodec::H264 => HardwareCodec::H264,
            // HEVC only with the `hevc` feature (M12.45).
            HdCodec::Hevc if cfg!(feature = "hevc") => HardwareCodec::HevcMain10,
            HdCodec::Hevc | HdCodec::Mpeg2 => return None,
        };
        if !matches!(pass, HdPass::Single) {
            return None;
        }
        let mean = first_hardware_mean(options, codec, frames);
        let lower_peak = nvidia_short(options, codec, frames, hardware_maker());
        Self::hardware_at(options, codec, (mean, lower_peak), factory, kept)
    }

    /// The hardware H.264 encoder at the average `mean` (bit/s) instead of [`hardware_config`]'s: the second of two
    /// passes (M12.47, [`second_pass_mean`]); with `lower_peak`, a target at its peak takes its peak down with it
    /// (M6.1471, [`config_at_mean`]).
    fn hardware_at_mean(
        options: &HdOptions,
        (mean, lower_peak): (u32, bool),
        kept: Option<bool>,
    ) -> Option<Self> {
        let factory = hardware_encoder()?;
        if options.codec != HdCodec::H264 {
            return None;
        }
        Self::hardware_at(
            options,
            HardwareCodec::H264,
            (mean, lower_peak),
            factory,
            kept,
        )
    }

    fn hardware_at(
        options: &HdOptions,
        codec: HardwareCodec,
        (mean, lower_peak): (u32, bool),
        factory: HardwareFactory,
        kept: Option<bool>,
    ) -> Option<Self> {
        let config = config_at_mean(hardware_config(options, codec, kept), mean, lower_peak);
        let encoder = factory(&config).ok()?;
        let frame = i64::from(options.fps_den)
            .checked_mul(10_000_000)?
            .checked_div(i64::from(options.fps_num))?;
        Some(Self::Hardware(HardwareState {
            encoder,
            codec,
            frame: frame.max(1),
            given: 0,
            last_pts: None,
            sets: Vec::new(),
        }))
    }

    /// An encoder for `pass` of a two-pass encode; `fields`: of pictures whose two fields were taken at different
    /// moments, the top one first or not ([`fields_from`]), which MPEG-2 codes with its field tools (M12.36) and both
    /// codecs mark in that order (M12.42: a source whose bottom field comes first stays so). H.264 codes the
    /// interlaced formats' frames as interlaced frames either way. M6.1250: MPEG-2's second pass shares its bits between
    /// the picture types as `like` (an I, a P and a B picture's bytes in another encode, [`HdPart::like`]). M6.1260: or
    /// aims at each of another encode's pictures, and both passes code its reference pictures as such
    /// ([`HdPart::like_pictures`]).
    fn with_pass(
        options: &HdOptions,
        (pass, like): (HdPass, Option<Like<'_>>),
        fields: Option<bool>,
    ) -> Result<Self, TranscodeError> {
        Self::with_pass_as(options, (pass, like), fields, Preset::Balanced)
    }

    /// [`HdEncoder::with_pass`], an H.264 encoder's with the encoder's `preset` (M6.1665: [`finer_pass`]).
    fn with_pass_as(
        options: &HdOptions,
        (pass, like): (HdPass, Option<Like<'_>>),
        fields: Option<bool>,
        preset: Preset,
    ) -> Result<Self, TranscodeError> {
        match options.codec {
            HdCodec::H264 => {
                let mut config = h264_config(options, fields);
                config.preset = preset;
                config.pass = match pass {
                    HdPass::Single | HdPass::Second(HdStats::Mpeg2(_)) => Pass::Single,
                    HdPass::First => Pass::First,
                    HdPass::Second(HdStats::H264(stats)) => Pass::Second(stats),
                };
                Encoder::new(config)
                    .map(|encoder| Self::H264(Box::new(encoder)))
                    .map_err(|error| TranscodeError::Encode(error.to_string()))
            }
            HdCodec::Hevc => hevc_encoder(options),
            HdCodec::Mpeg2 => {
                let mut encoder = mpeg2_encoder(options)?;
                encoder.set_quality(options.quality);
                encoder.set_b_frames(options.preset.b_frames(crate::picture::B_FRAMES));
                // M6.1328: the preset's least rate (before the second pass's plan, which keeps it too).
                encoder.set_min_bitrate(options.preset.min_kbps.saturating_mul(1000));
                // M6.952: what stays in the picture is quantised finer than what is soon gone.
                encoder.set_look_ahead(true);
                if let Some(top_first) = fields {
                    encoder.set_interlaced(top_first);
                } else if options.has_fields() {
                    // M6.1332: an interlaced format's frames of one moment each, marked in the preset's order, or (M6.1414)
                    // in the format's.
                    encoder.set_frames_top_first(!options.bottom_first());
                }
                if let Some(Like::Pictures(pictures)) = like {
                    encoder.set_references(
                        pictures
                            .iter()
                            .map(|picture| !picture.bidirectional)
                            .collect(),
                    );
                }
                match &pass {
                    HdPass::Second(HdStats::Mpeg2(first)) => match like {
                        Some(Like::Sizes(sizes)) => encoder.plan_second_pass_like(first, sizes),
                        Some(Like::Pictures(pictures)) => {
                            encoder.plan_second_pass_as(first, pictures);
                        }
                        None => encoder.plan_second_pass(first),
                    },
                    // M6.740: the first pass measures with Test Model 5's rate control, as before.
                    HdPass::First => encoder.set_first_pass(),
                    HdPass::Single | HdPass::Second(_) => {}
                }
                let (config, _) = mpeg2_config(options)?;
                Ok(Self::Mpeg2(
                    Box::new(encoder),
                    Vec::new(),
                    Box::new(HdGops::new(config.gop_size)),
                ))
            }
        }
    }

    /// M6.1027: the H.264 encoder at one `quantiser` (that of the P pictures) instead of a bit rate, of the same stream
    /// otherwise as [`HdEncoder::with_pass`]'s.
    fn at_quantiser(
        options: &HdOptions,
        quantiser: u8,
        fields: Option<bool>,
    ) -> Result<Self, TranscodeError> {
        let mut config = h264_config(options, fields);
        config.rate = RateControl::Qp(quantiser);
        Encoder::new(config)
            .map(|encoder| Self::H264(Box::new(encoder)))
            .map_err(|error| TranscodeError::Encode(error.to_string()))
    }

    /// The sequence parameter set (a NAL unit) of the H.264 encoder's streams.
    fn parameter_set(options: &HdOptions, fields: Option<bool>) -> Result<Vec<u8>, TranscodeError> {
        Encoder::new(h264_config(options, fields))
            .map(|encoder| encoder.sps_pps().0)
            .map_err(|error| TranscodeError::Encode(error.to_string()))
    }

    /// Says how many frames the video has (M6.740): MPEG-2's one-pass VBR then ends on its target.
    fn set_frame_count(&mut self, frames: u64) {
        if let Self::Mpeg2(encoder, ..) = self {
            encoder.set_frame_count(frames);
        }
    }

    /// Gives a one-pass VBR what every frame costs ([`scan_range`]): MPEG-2's (M6.741) and H.264's (M6.751).
    fn set_scan(&mut self, scan: HdScan) -> Result<(), TranscodeError> {
        match (self, scan) {
            (Self::Mpeg2(encoder, ..), HdScan::Mpeg2(scan, ..)) => encoder.set_scan(*scan),
            (Self::H264(encoder), HdScan::H264(scan)) => encoder
                .set_scan(&scan)
                .map_err(|error| TranscodeError::Encode(error.to_string()))?,
            _ => {}
        }
        Ok(())
    }

    /// What a first pass measured.
    fn stats(&self) -> Option<HdStats> {
        match self {
            Self::H264(encoder) => encoder.pass_stats().map(HdStats::H264),
            Self::Hardware(_) => None,
            #[cfg(feature = "hevc")]
            Self::Hevc(..) => None,
            Self::Mpeg2(_, pictures, _) => Some(HdStats::Mpeg2(pictures.clone())),
        }
    }

    /// Encodes picture `index`: the pictures that are ready (H.264 holds some back to reorder them).
    fn encode(
        &mut self,
        planes: &YuvPlanes,
        index: i64,
        options: &HdOptions,
    ) -> Result<Vec<Coded>, TranscodeError> {
        self.encode_packed(planes, None, index, options)
    }

    /// The hardware encoder's picture layout for pictures of `options` (M6.575: [`encode_range`] makes it on the
    /// decoding thread, which has time to spare, instead of the thread that feeds the encoder): NV12 at the size.
    fn packing(&self, options: &HdOptions) -> Option<(usize, usize)> {
        matches!(self, Self::Hardware(_)).then(|| {
            (
                usize::try_from(options.width).unwrap_or(0),
                usize::try_from(options.height).unwrap_or(0),
            )
        })
    }

    /// [`HdEncoder::encode`], with the picture already in the hardware encoder's layout when `packed` (NV12 from
    /// [`HdEncoder::packing`]).
    fn encode_packed(
        &mut self,
        planes: &YuvPlanes,
        packed: Option<&[u8]>,
        index: i64,
        options: &HdOptions,
    ) -> Result<Vec<Coded>, TranscodeError> {
        match self {
            Self::H264(encoder) => Ok(encoder
                .encode(&planes.frame(), index)
                .map_err(|error| TranscodeError::Encode(error.to_string()))?
                .into_iter()
                .map(Coded::from)
                .collect()),
            #[cfg(feature = "hevc")]
            Self::Hevc(encoder, sets) => {
                let (y, u, v) = (ten_bit(&planes.y), ten_bit(&planes.u), ten_bit(&planes.v));
                let packet = encoder
                    .encode(&craft_video::hevc::Frame {
                        y: &y,
                        u: &u,
                        v: &v,
                        y_stride: planes.y_stride,
                        uv_stride: planes.uv_stride,
                    })
                    .map_err(|error| TranscodeError::Encode(error.to_string()))?;
                let data = hevc_annex_b(&packet.data, packet.keyframe.then_some(sets.as_slice()))?;
                Ok(vec![Coded {
                    data,
                    pts: index,
                    dts: index,
                    keyframe: packet.keyframe,
                }])
            }
            Self::Hardware(state) => {
                let size = (
                    usize::try_from(options.width).unwrap_or(0),
                    usize::try_from(options.height).unwrap_or(0),
                );
                let picture = match (state.codec, packed) {
                    (HardwareCodec::H264, Some(nv12)) => std::borrow::Cow::Borrowed(nv12),
                    (HardwareCodec::H264, None) => std::borrow::Cow::Owned(nv12_of(planes, size)?),
                    (HardwareCodec::HevcMain10, Some(nv12)) => {
                        std::borrow::Cow::Owned(p010_of(nv12))
                    }
                    (HardwareCodec::HevcMain10, None) => {
                        std::borrow::Cow::Owned(p010_of(&nv12_of(planes, size)?))
                    }
                };
                let pts = index.saturating_mul(state.frame);
                let packets = state
                    .encoder
                    .encode(&picture, pts)
                    .map_err(TranscodeError::Encode)?;
                state.coded(packets)
            }
            Self::Mpeg2(encoder, pictures, gops) => {
                let (config, _) = mpeg2_config(options)?;
                let frame = mpeg2_frame(planes, config.format.coded_size(config.standard))?;
                let (start, look) = gops.starts(u64::try_from(index).unwrap_or_default(), &frame);
                let coded = encoder
                    .push_look(&frame, &look, start)
                    .map_err(|error| TranscodeError::Encode(error.to_string()))?;
                Ok(mpeg2_coded(coded, pictures))
            }
        }
    }

    /// The pictures still held back.
    fn flush(&mut self) -> Result<Vec<Coded>, TranscodeError> {
        match self {
            Self::H264(encoder) => Ok(encoder.flush().into_iter().map(Coded::from).collect()),
            // No pictures are held back.
            #[cfg(feature = "hevc")]
            Self::Hevc(..) => Ok(Vec::new()),
            Self::Hardware(state) => {
                let packets = state.encoder.finish().map_err(TranscodeError::Encode)?;
                state.coded(packets)
            }
            Self::Mpeg2(encoder, pictures, _) => {
                let coded = encoder
                    .flush()
                    .map_err(|error| TranscodeError::Encode(error.to_string()))?;
                Ok(mpeg2_coded(coded, pictures))
            }
        }
    }
}

/// MPEG-2 pictures in decoding order as coded units (frame numbers): shown at their place in display order, decoded
/// one frame before their place in decoding order (with B pictures a reference picture is decoded a frame before
/// the B pictures shown ahead of it; I and P pictures alone are decoded as shown). Their statistics go to `stats`
/// for a first pass of two.
fn mpeg2_coded(
    coded: Vec<disccraft_mpeg2venc::encoder::CodedPicture>,
    stats: &mut Vec<disccraft_mpeg2venc::encoder::PictureStats>,
) -> Vec<Coded> {
    coded
        .into_iter()
        .map(|picture| {
            let decoding = i64::try_from(stats.len()).unwrap_or(i64::MAX);
            stats.push(picture.stats);
            let pts = i64::try_from(picture.display).unwrap_or(i64::MAX);
            let dts = if crate::picture::B_FRAMES > 0 {
                decoding - 1
            } else {
                pts
            };
            Coded {
                data: picture.data,
                pts,
                dts,
                keyframe: picture.gop_start,
            }
        })
        .collect()
}

/// The HEVC encoder (M12.43) of a transcode, with its parameter sets as Annex B.
#[cfg(feature = "hevc")]
fn hevc_encoder(options: &HdOptions) -> Result<HdEncoder, TranscodeError> {
    let mut config = craft_video::hevc::EncoderConfig::new(
        options.width,
        options.height,
        options.fps_num,
        options.fps_den,
    );
    config.profile = craft_video::hevc::Profile::Main10;
    config.rate = craft_video::hevc::RateControl::Bitrate {
        kbps: options.target_kbps,
    };
    config.keyint = keyint(options);
    let encoder = craft_video::hevc::Encoder::new(config)
        .map_err(|error| TranscodeError::Encode(error.to_string()))?;
    let mut sets = Vec::new();
    for set in encoder.parameter_sets() {
        sets.extend_from_slice(&[0, 0, 0, 1]);
        sets.extend_from_slice(&set);
    }
    Ok(HdEncoder::Hevc(Box::new(encoder), sets))
}

/// Without the `hevc` feature (M12.45: HEVC is left out of the published programs until the patent check of
/// AGENTS.md rule 6) an HEVC transcode is refused.
#[cfg(not(feature = "hevc"))]
fn hevc_encoder(_options: &HdOptions) -> Result<HdEncoder, TranscodeError> {
    Err(TranscodeError::Encode(
        "HEVC is not in this build of DiscCraft".to_string(),
    ))
}

/// 8-bit samples as 10-bit ones (M12.43: the pictures are made at 8 bits; Main 10 carries them shifted up).
#[cfg(feature = "hevc")]
fn ten_bit(samples: &[u8]) -> Vec<u16> {
    samples
        .iter()
        .map(|sample| u16::from(*sample) << 2)
        .collect()
}

/// An HEVC access unit as Annex B (M12.43): an access unit delimiter (H.265 7.3.2.5, pic_type 2: any slice type),
/// `parameter_sets` (already Annex B) before an IDR picture, then each NAL unit of `coded` (each prefixed by a 4-byte
/// length, ISO/IEC 14496-15) after a start code.
#[cfg(feature = "hevc")]
fn hevc_annex_b(coded: &[u8], parameter_sets: Option<&[u8]>) -> Result<Vec<u8>, TranscodeError> {
    let broken = || TranscodeError::Encode("a malformed HEVC access unit".to_string());
    let mut out = Vec::with_capacity(coded.len().saturating_add(64));
    // nal_unit_type 35 (AUD), layer 0, temporal id 1; pic_type 2 and the RBSP stop bit.
    out.extend_from_slice(&[0, 0, 0, 1, 0x46, 0x01, 0x50]);
    if let Some(sets) = parameter_sets {
        out.extend_from_slice(sets);
    }
    let mut at = 0usize;
    while at < coded.len() {
        let length: [u8; 4] = coded
            .get(at..at.checked_add(4).ok_or_else(broken)?)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(broken)?;
        let start = at.checked_add(4).ok_or_else(broken)?;
        let end = start
            .checked_add(usize::try_from(u32::from_be_bytes(length)).map_err(|_| broken())?)
            .ok_or_else(broken)?;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(coded.get(start..end).ok_or_else(broken)?);
        at = end;
    }
    Ok(out)
}

/// An NV12 picture as P010 (M12.44): each 8-bit sample carried at 10 bits (shifted up by 2, as the CPU's HEVC
/// takes them), in the top 10 bits of a little-endian 16-bit word.
fn p010_of(nv12: &[u8]) -> Vec<u8> {
    nv12.iter().flat_map(|sample| [0, *sample]).collect()
}

/// The NAL units of an Annex B access unit (each without its start code).
fn annex_b_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut at = 0usize;
    while let Some(window) = data.get(at..at.saturating_add(3)) {
        if window == [0, 0, 1] {
            starts.push(at.saturating_add(3));
            at = at.saturating_add(3);
        } else {
            at = at.saturating_add(1);
        }
    }
    starts
        .iter()
        .enumerate()
        .filter_map(|(place, start)| {
            let mut end = starts
                .get(place.saturating_add(1))
                .map_or(data.len(), |next| next.saturating_sub(3));
            // A four-byte start code leaves a zero byte before the next one.
            while end > *start && data.get(end.saturating_sub(1)) == Some(&0) {
                end = end.saturating_sub(1);
            }
            data.get(*start..end).filter(|unit| !unit.is_empty())
        })
        .collect()
}

/// A hardware encoder's HEVC access unit as the Blu-ray's (M12.44, as [`hevc_annex_b`]): an access unit delimiter
/// first, then on an IDR picture (`key`) the parameter sets (VPS, SPS, PPS: the picture's own, or else the last ones
/// `sets` keeps), then the rest of its NAL units in their order, each after a four-byte start code.
fn hevc_hardware_unit(
    data: &[u8],
    key: bool,
    sets: &mut Vec<u8>,
) -> Result<Vec<u8>, TranscodeError> {
    let units = annex_b_units(data);
    if units.is_empty() {
        return Err(TranscodeError::Encode(
            "an empty HEVC access unit from the hardware encoder".to_string(),
        ));
    }
    let kind = |unit: &[u8]| unit.first().map_or(0, |byte| (byte >> 1) & 0x3F);
    let mut own = Vec::new();
    for unit in units.iter().filter(|unit| (32..=34).contains(&kind(unit))) {
        own.extend_from_slice(&[0, 0, 0, 1]);
        own.extend_from_slice(unit);
    }
    if !own.is_empty() {
        sets.clone_from(&own);
    }
    if key && sets.is_empty() {
        return Err(TranscodeError::Encode(
            "an HEVC IDR picture without parameter sets from the hardware encoder".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(data.len().saturating_add(sets.len()).saturating_add(8));
    // nal_unit_type 35 (AUD), layer 0, temporal id 1; pic_type 2 and the RBSP stop bit.
    out.extend_from_slice(&[0, 0, 0, 1, 0x46, 0x01, 0x50]);
    if key || !own.is_empty() {
        out.extend_from_slice(sets);
    }
    for unit in units.iter().filter(|unit| !(32..=35).contains(&kind(unit))) {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    Ok(out)
}

/// One access unit of the elementary stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessUnit {
    /// Byte offset of the access unit in the elementary stream.
    pub offset: u64,
    /// Byte length of the access unit.
    pub len: u32,
    /// Presentation time in 90 kHz units.
    pub pts: i64,
    /// Decode time in 90 kHz units.
    pub dts: i64,
    /// Whether the access unit starts with a keyframe.
    pub keyframe: bool,
}

/// Magic bytes for the access-unit index file.
const MAGIC: &[u8; 4] = b"DCH1";
/// Size of the index header in bytes.
const INDEX_HEADER_SIZE: usize = 8;
/// Size of one index entry in bytes.
const INDEX_ENTRY_SIZE: usize = 29;
/// Fixed-point shift used for bilinear sampling.
const FIXED_POINT_SHIFT: u32 = 16;
/// Fixed-point representation of one.
const FIXED_POINT_ONE: u64 = 1 << FIXED_POINT_SHIFT;
/// Fixed-point representation of one as u32.
const FIXED_POINT_ONE_U32: u32 = 1 << FIXED_POINT_SHIFT;
/// Maximum supported output dimension.
const MAX_DIMENSION: u32 = 4096;
/// Progress reporting interval in frames.
const PROGRESS_INTERVAL: u64 = 10;

/// Rectangle where source content is placed in the HD frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Geometry {
    /// Left coordinate.
    x: u32,
    /// Top coordinate.
    y: u32,
    /// Content width.
    width: u32,
    /// Content height.
    height: u32,
}

/// Owned YUV 4:2:0 planes for one frame.
struct YuvPlanes {
    /// Luma plane.
    y: Vec<u8>,
    /// Chroma blue plane.
    u: Vec<u8>,
    /// Chroma red plane.
    v: Vec<u8>,
    /// Luma stride.
    y_stride: usize,
    /// Chroma stride.
    uv_stride: usize,
}

impl YuvPlanes {
    /// Borrow the planes as an encoder frame.
    fn frame(&self) -> YuvFrame<'_> {
        YuvFrame {
            y: &self.y,
            u: &self.u,
            v: &self.v,
            y_stride: self.y_stride,
            uv_stride: self.uv_stride,
        }
    }
}

/// Writes elementary-stream packets and collects their index entries.
struct PacketWriter<'a, W: Write> {
    /// Underlying byte writer.
    writer: &'a mut W,
    /// Path used for I/O error reporting.
    path: &'a Path,
    /// Current stream offset.
    offset: u64,
    /// The frames of the stream before the first one written here.
    before: i64,
    /// Collected access-unit entries.
    units: Vec<AccessUnit>,
}

impl<'a, W: Write> PacketWriter<'a, W> {
    /// Create a packet writer.
    fn new(writer: &'a mut W, path: &'a Path) -> Self {
        Self {
            writer,
            path,
            offset: 0,
            before: 0,
            units: Vec::new(),
        }
    }

    /// Write one packet and append its index entry.
    fn write_packet(&mut self, packet: &Coded, options: &HdOptions) -> Result<(), TranscodeError> {
        let len = u32::try_from(packet.data.len())
            .map_err(|_| TranscodeError::Unsupported("packet too large".to_string()))?;
        self.writer
            .write_all(&packet.data)
            .map_err(|error| io_error(self.path, error))?;

        let start = self.offset;
        self.offset = start
            .checked_add(u64::from(len))
            .ok_or_else(|| TranscodeError::Unsupported("stream offset overflow".to_string()))?;

        let pts = frame_time_to_90k(packet.pts.saturating_add(self.before), options)?;
        let dts = frame_time_to_90k(packet.dts.saturating_add(self.before), options)?;
        self.units.push(AccessUnit {
            offset: start,
            len,
            pts,
            dts,
            keyframe: packet.keyframe,
        });
        Ok(())
    }

    /// M6.1050: writes `data`, the next pictures of the stream, whose access units are `units` in it.
    fn append(&mut self, data: &[u8], units: Vec<AccessUnit>) -> Result<(), TranscodeError> {
        self.writer
            .write_all(data)
            .map_err(|error| io_error(self.path, error))?;
        let start = self.offset;
        self.offset = u64::try_from(data.len())
            .ok()
            .and_then(|len| start.checked_add(len))
            .ok_or_else(|| TranscodeError::Unsupported("stream offset overflow".to_string()))?;
        self.units.extend(units.into_iter().map(|unit| AccessUnit {
            offset: unit.offset.saturating_add(start),
            ..unit
        }));
        Ok(())
    }

    /// Flush the underlying writer.
    fn flush(&mut self) -> Result<(), TranscodeError> {
        self.writer
            .flush()
            .map_err(|error| io_error(self.path, error))
    }

    /// Borrow collected index entries.
    fn units(&self) -> &[AccessUnit] {
        &self.units
    }
}

/// Encode the video of `input` to an Annex B H.264 stream and access-unit index.
pub fn transcode_h264(
    input: &Path,
    es_out: &Path,
    index_out: &Path,
    options: &HdOptions,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    transcode_h264_range(
        input,
        (es_out, index_out),
        options,
        (Tick(0), None),
        None,
        progress,
    )
}

/// The part of a source of `total` length that `range` (a start and an end, `None` = the source's end) names:
/// where it starts and how long it is. A range outside the source is cut to it.
fn source_range(total: Tick, range: (Tick, Option<Tick>)) -> (Tick, Tick) {
    let total = total.0.max(0);
    let start = range.0.0.clamp(0, total);
    let end = range.1.map_or(total, |end| end.0.clamp(start, total));
    (Tick(start), Tick(end.saturating_sub(start)))
}

/// A part of an input to encode ([`transcode_h264_part`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HdPart {
    /// Where it starts and ends in the input's time (`None`: at the input's end).
    pub range: (Tick, Option<Tick>),
    /// M6.810: as how many pictures, from the start on, when not as many as its length makes (the last picture stays on
    /// screen when the input ends before them).
    pub pictures: Option<u64>,
    /// M6.877: it is a second or so between pictures that are there already. The processor encodes it, whatever encodes the
    /// others: the rate control of a graphics card takes longer than that to settle (the first pictures of so short a part
    /// took the bits of the others, 44 dB and then 29).
    pub between: bool,
    /// M6.1250: the bytes an I, a P and a B picture took on average in the encode the part's pictures are to look like (a
    /// chapter's group encoded again): MPEG-2's second pass shares its bits between the types as those. Its target may then be
    /// above the peak, in two passes: the caller sees that the buffer holds what it takes.
    pub like: Option<[u32; 3]>,
    /// M6.1260: the pictures of the encode the part's pictures are to look like (a chapter's group of a clip encoded in
    /// two passes), in display order from the part's first: what each took, its quantiser_scale_code and its type. MPEG-2
    /// codes the same pictures as reference pictures, and its second pass aims each at what its own took, no finer than
    /// that took it ([`disccraft_mpeg2venc::encoder::Encoder::plan_second_pass_as`]). Its target may be above the peak, as
    /// with [`HdPart::like`] (instead of which it is taken).
    pub like_pictures: Option<Vec<disccraft_mpeg2venc::encoder::PictureStats>>,
}

/// [`transcode_h264`] of a part of the input: from `range.0` to `range.1` of its time (`None`: to its end). The
/// stream's times start at zero. M6.760: `scan_file`, where MPEG-2's one-pass VBR keeps its scan of the frames
/// (as a DVD's, [`crate::TranscodeOptions::scan_file`]): one there of as many frames is read instead of decoding the
/// source once more (an encode at only another bit rate).
pub fn transcode_h264_range(
    input: &Path,
    out: (&Path, &Path),
    options: &HdOptions,
    range: (Tick, Option<Tick>),
    scan_file: Option<&Path>,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    let part = HdPart {
        range,
        ..HdPart::default()
    };
    transcode_h264_part(input, out, options, &part, scan_file, progress)
}

/// [`transcode_h264_range`] of the part `part` of the input.
pub fn transcode_h264_part(
    input: &Path,
    out: (&Path, &Path),
    options: &HdOptions,
    part: &HdPart,
    scan_file: Option<&Path>,
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    transcode_h264_part_told(
        input,
        out,
        options,
        part,
        scan_file,
        &mut |fraction, step| {
            if step != HdStep::KeptOver {
                progress(fraction);
            }
        },
    )
}

/// M6.1671: what an HD encode is doing, told with how far it is ([`transcode_h264_part_told`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdStep {
    /// Encoding the video: its pass, or a two-pass's two.
    Encoding,
    /// Encoding it again to keep to its bit rate, as it came out over it: lower on a hardware encoder (M6.1425), with the
    /// processor encoder's finer decisions (M6.1665).
    Again,
    /// M6.1679: it came out over its bit rate and is not encoded again to keep to it, as the drive has no room for the
    /// stream once more (M6.1671): it stays as it came out, larger than its target. Told once, where that pass would
    /// have begun (how far it is, as before it), and the encode goes on to its end.
    KeptOver,
}

/// M6.1679: whether the drive of `es_out` has room now to encode again the stream of `frames` pictures with `options`
/// that came out over its target ([`HdStep::KeptOver`]): the room a pass made again asks for
/// ([`room_to_make_again_bytes`], and what the other passes made again at this moment hold). M6.1689: `first`, the bytes
/// it came out as where it was first found over its target, as [`room_to_make_again_bytes`] has it.
#[must_use]
pub fn room_to_make_again(
    es_out: &Path,
    first: Option<u64>,
    frames: u64,
    options: &HdOptions,
) -> bool {
    again_room::room_of(
        es_out,
        room_to_make_again_bytes(es_out, first, frames, options),
    )
    .is_some()
}

/// M6.1679: the bytes the drive of `es_out` needs free to encode again the stream of `frames` pictures with `options`
/// there, that came out over its target: as large as it is, and at least a tenth over the target (M6.1682), as a pass made
/// again holds them ([`room_to_make_again`]).
///
/// M6.1689: of one that was made again and came out over still, smaller, before the pass after that found no room
/// (`first`: the bytes it came out as where it was first found over its target, before any pass made it again; `None`
/// for as it is): encoded again from its start, it comes out as large as it was first, where the room of a pass made
/// again is asked for: that room for it as large as that, and what it is larger than the one there now. The room of the
/// one there now was said and asked for, less than that: a drive given it took the stream away, encoded it as large as
/// it was first, had no room to make it again there, and kept it so, larger than the one taken away, and said more.
#[must_use]
pub fn room_to_make_again_bytes(
    es_out: &Path,
    first: Option<u64>,
    frames: u64,
    options: &HdOptions,
) -> u64 {
    let now = bytes_of(es_out);
    let first = first.unwrap_or(now);
    again_room::room_for(first, target_bytes(frames, options))
        .saturating_add(first.saturating_sub(now))
}

/// The bytes of the file `path` (0 for none).
fn bytes_of(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |meta| meta.len())
}

/// [`transcode_h264_part`], telling with how far it is what it is doing ([`HdStep`]). M6.1671: an encode made again to keep
/// to its bit rate goes on from where its first pass ended (nine tenths of the work, as a hardware encoder's), each pass
/// in a share of the rest; it was not told, and stood at the whole of the work for as long again or more. M6.1679: one that
/// the drive has no room to make again is told as [`HdStep::KeptOver`].
pub fn transcode_h264_part_told(
    input: &Path,
    out: (&Path, &Path),
    options: &HdOptions,
    part: &HdPart,
    scan_file: Option<&Path>,
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<u64, TranscodeError> {
    // M6.1250: MPEG-2's second pass of a part between pictures that are there already (M6.1260: its pictures').
    let like = match (&part.like_pictures, part.like) {
        (Some(pictures), _) => Some(Like::Pictures(pictures)),
        (None, Some(sizes)) => Some(Like::Sizes(sizes)),
        (None, None) => None,
    }
    .filter(|_| {
        part.between && options.mode == crate::RateMode::Vbr2Pass && options.codec == HdCodec::Mpeg2
    });
    validate_options(options, like.is_some())?;
    let (source, _reading) = crate::readers::to_convert(input)?;
    let source = source
        .on_a_disc_of((options.fps_num, options.fps_den))
        .with_same_times();
    let (start, frames) = frames_of(&source, options, part)?;
    transcode_part(
        &source,
        out,
        (options, like),
        (start, frames, !part.between),
        scan_file,
        progress,
    )
}

/// How many HD encodes of the processor's work at a time (Preferences ▸ Memory, the processor's threads): more than that
/// wait for one another.
#[must_use]
pub fn encodes_at_a_time() -> usize {
    crate::decoded_room::hd_at_a_time()
}

/// M6.1097: whether the encode of `part` of `input` is best made by itself, as it fills the computer: it is encoded in
/// stretches, several at a time, or by the graphics card. Any other keeps a few of the processor's threads busy.
#[must_use]
pub fn fills_the_computer(input: &Path, options: &HdOptions, part: &HdPart) -> bool {
    if hardware_encoder().is_some()
        && options.codec != HdCodec::Mpeg2
        && hardware_may_make(input, options)
    {
        return true;
    }
    let Ok(source) = Source::open(input) else {
        return true;
    };
    let frames = frames_of(&source, options, part);
    frames.is_ok_and(|(_, frames)| !stretches::of(frames, options).is_empty())
        && stretches::several(&source, options)
}

/// M6.1618: whether the hardware may make the H.264 or HEVC of `input` for `options`: its encoder takes the processor's
/// frames, or (without, [`set_hardware_frames`]) the H.264 is coded as fields, or the graphics card may decode the
/// source itself ([`gpu_pass`]).
fn hardware_may_make(input: &Path, options: &HdOptions) -> bool {
    hardware_frames()
        || (options.codec == HdCodec::H264
            && (options.has_fields()
                || (gpu_transcoder().is_some()
                    && crate::coded_video::CodedVideo::open(input).is_some())))
}

/// Where `part` begins in `source`, and how many pictures it is encoded as.
fn frames_of(
    source: &Source,
    options: &HdOptions,
    part: &HdPart,
) -> Result<(Tick, u64), TranscodeError> {
    let (start, length) = source_range(source.info().duration, part.range);
    let frames = match part.pictures {
        Some(pictures) => pictures.max(1),
        None => frame_count(length, options)?,
    };
    Ok((start, frames))
}

/// The `frames` pictures of `source` from `range_start` on, encoded ([`transcode_h264_range`]), by the registered hardware
/// encoder if there is one and `hardware` says so.
fn transcode_part(
    source: &Source,
    (es_out, index_out): (&Path, &Path),
    (options, like): (&HdOptions, Option<Like<'_>>),
    (range_start, frames, hardware): (Tick, u64, bool),
    scan_file: Option<&Path>,
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<u64, TranscodeError> {
    let fields = fields_from(source, options);
    let kept = stream_top_first(fields, options);

    // M12.40: the registered hardware encoder first, for the streams it makes (H.264 in one pass; HEVC, M12.44, is
    // always one); a failure (but a stop) encodes the video again on the CPU. M12.47: a two-pass H.264 on the
    // hardware is its one pass, then (when the size came out off the target) once more at a corrected average
    // ([`second_pass_mean`]).
    let hardware_two_pass = hardware
        && options.mode == crate::RateMode::Vbr2Pass
        && options.codec == HdCodec::H264
        && frames > 1;
    // M6.1425: and a one-pass VBR H.264 once more lower when it came out over its target (its first pass shown as nine
    // tenths of the work, the rest when it is made again). M6.1761: and a constant rate's (an asset's own: CBR), which
    // was kept as it came out: up to what its decoder buffer holds at the start (NVIDIA's waits nine tenths of a second
    // of the rate) went on top of the rate, and NVIDIA's at 15 Mbit/s came out 9.8 % over in 3 seconds of natural
    // pictures, 9.3 % in 6, 2.7 % in 17 of 720p59.94 and 1.1 % at 25 Mbit/s in 42 (the processor's 1.4 % under to 0.4 %
    // over), where the disc's estimate counts the hardware's H.264 no more than [`OVER_KEPT`] over its rate: a disc made
    // the size of its estimate came out larger than it.
    let again = hardware_two_pass
        || (hardware
            && matches!(options.mode, crate::RateMode::Vbr | crate::RateMode::Cbr)
            && options.codec == HdCodec::H264
            && frames > 1);
    let first_span = if hardware_two_pass {
        0.5
    } else if again {
        FIRST_SHARE
    } else {
        1.0
    };
    // M12.55: on the graphics card first, for the sources it takes; one that it cannot make (but for a stop) goes on.
    // M12.60: an interlaced source whose fields stay apart too ([`gpu_pass`] takes it at its own height); M12.69: any
    // other interlaced source, made the moments of its fields.
    if hardware && (options.mode != crate::RateMode::Vbr2Pass || hardware_two_pass) {
        match gpu_pass(
            (source, range_start, frames),
            options,
            None,
            (es_out, index_out),
            &mut |fraction| progress(fraction * first_span, HdStep::Encoding),
        ) {
            Ok(Some(written)) => {
                if again {
                    later_gpu_passes(
                        (source, range_start, frames),
                        options,
                        (written, hardware_two_pass),
                        (es_out, index_out),
                        &mut |fraction, step| {
                            progress(first_span + fraction * (1.0 - first_span), step);
                        },
                    )?;
                }
                progress(1.0, HdStep::Encoding);
                return Ok(frames);
            }
            Ok(None) => {}
            Err(error) if crate::stop_requested() => return Err(error),
            Err(_) => {}
        }
    }
    if hardware
        && (options.mode != crate::RateMode::Vbr2Pass
            || options.codec == HdCodec::Hevc
            || hardware_two_pass)
        && let Some(mut encoder) = HdEncoder::hardware(options, (&HdPass::Single, frames), kept)
    {
        let made = hardware_pass(
            (source, range_start, frames),
            (options, fields),
            &mut encoder,
            (es_out, index_out),
            &mut |fraction| progress(fraction * first_span, HdStep::Encoding),
        );
        match made {
            Ok(written) => {
                if again {
                    later_hardware_passes(
                        (source, range_start, frames),
                        (options, fields),
                        (written, hardware_two_pass),
                        (es_out, index_out),
                        &mut |fraction, step| {
                            progress(first_span + fraction * (1.0 - first_span), step);
                        },
                    )?;
                }
                progress(1.0, HdStep::Encoding);
                return Ok(frames);
            }
            Err(error) if crate::stop_requested() => return Err(error),
            Err(_) => {}
        }
    }

    // M6.1665: and made again finer when it came out over its target (a part between pictures that are there already
    // is not). M6.1671: its first pass shown as nine tenths of the work then, as a hardware encoder's.
    let finer = hardware && options.codec == HdCodec::H264 && frames > 1;
    let cpu_span = if finer { FIRST_SHARE } else { 1.0 };
    cpu_pass(
        source,
        (es_out, index_out),
        (options, like, fields),
        (range_start, frames, Preset::Balanced),
        scan_file,
        &mut |fraction| progress(fraction * cpu_span, HdStep::Encoding),
    )?;
    if finer {
        finer_pass(
            source,
            (es_out, index_out),
            (options, fields),
            (range_start, frames),
            &mut |fraction, step| progress(cpu_span + fraction * (1.0 - cpu_span), step),
        )?;
    }
    progress(1.0, HdStep::Encoding);
    Ok(frames)
}

/// M6.1671: the share of the work an HD encode that may be made again for coming out over its target shows its first pass
/// as (M6.1425: a hardware encoder's one pass), the rest for the passes made again, when there are any.
const FIRST_SHARE: f32 = 0.9;

/// The processor's encode of the `frames` pictures of `source` from `range_start` on to `es_out` and `index_out`
/// ([`transcode_part`]): its H.264 with the encoder's `preset`, M6.1665: Balanced, or Quality to make a stream that came
/// out over its target again ([`finer_pass`]).
fn cpu_pass(
    source: &Source,
    (es_out, index_out): (&Path, &Path),
    (options, like, fields): (&HdOptions, Option<Like<'_>>, Option<FieldsFrom>),
    (range_start, frames, preset): (Tick, u64, Preset),
    scan_file: Option<&Path>,
    progress: &mut dyn FnMut(f32),
) -> Result<(), TranscodeError> {
    let kept = stream_top_first(fields, options);
    // M6.1050: the processor's H.264 in stretches, several at a time, unless it is as short as one, or (M6.1054) the computer
    // too small for two at a time.
    let stretches = stretches::of(frames, options);
    if !stretches.is_empty() && stretches::several(source, options) {
        let video = stretches::Video {
            source,
            start: range_start,
            options,
            fields,
            preset,
        };
        let file = File::create(es_out).map_err(|error| io_error(es_out, error))?;
        let mut writer = BufWriter::new(file);
        let mut packets = PacketWriter::new(&mut writer, es_out);
        video.encode(&stretches, &mut packets, progress)?;
        packets.flush()?;
        let mut units = packets.units;
        drop(writer);
        keep_to_the_buffer(
            (source, range_start, frames),
            (options, fields),
            es_out,
            &mut units,
        )?;
        write_h264_index(index_out, &units)?;
        return Ok(());
    }

    // VBR 2 pass (M6.328): the video is gone through once to measure it, writing nothing, then encoded by what
    // was measured; the progress runs once over both passes. HEVC is encoded in one (M12.43).
    let two_pass =
        options.mode == crate::RateMode::Vbr2Pass && frames > 1 && options.codec != HdCodec::Hevc;
    let pass = if two_pass {
        // (M6.1260: with the reference pictures of the encode it is to look like.)
        let mut first = HdEncoder::with_pass_as(options, (HdPass::First, like), kept, preset)?;
        let mut nowhere = std::io::sink();
        let mut discarded = PacketWriter::new(&mut nowhere, es_out);
        encode_range(
            (source, range_start, frames),
            (options, fields),
            &mut first,
            &mut discarded,
            &mut |fraction| progress(fraction * 0.5),
        )?;
        let stats = first
            .stats()
            .ok_or_else(|| TranscodeError::Encode("the first pass measured nothing".to_string()))?;
        HdPass::Second(stats)
    } else {
        HdPass::Single
    };
    // M6.741: MPEG-2's one-pass VBR sees what every frame costs before it codes them (a target at the peak is a
    // constant rate); M6.751: H.264's too.
    let scanned = !two_pass
        && options.mode == crate::RateMode::Vbr
        && frames > 1
        && match options.codec {
            HdCodec::Mpeg2 => {
                mpeg2_config(options).is_ok_and(|(config, _)| config.bitrate < config.max_bitrate)
            }
            HdCodec::H264 => options.target_kbps < options.max_kbps,
            HdCodec::Hevc => false,
        };
    // M6.760: MPEG-2's scan kept from an encode at another bit rate is read instead (H.264's is measured each time).
    let kept_scan = (scanned && options.codec == HdCodec::Mpeg2)
        .then(|| crate::picture::kept_scan(scan_file, frames))
        .flatten()
        .map(|scan| HdScan::kept(options, scan))
        .transpose()?;
    let measured = scanned && kept_scan.is_none();
    let scan = if measured {
        let scan = scan_range(
            (source, range_start, frames),
            (options, fields),
            &mut |fraction| progress(fraction * crate::picture::SCAN_SHARE),
        )?;
        if let (Some(path), HdScan::Mpeg2(mpeg2, ..)) = (scan_file, &scan) {
            crate::picture::keep_scan(path, mpeg2);
        }
        Some(scan)
    } else {
        kept_scan
    };
    let (from, span) = if two_pass {
        (0.5, 0.5)
    } else if measured {
        (crate::picture::SCAN_SHARE, 1.0 - crate::picture::SCAN_SHARE)
    } else {
        (0.0, 1.0)
    };

    let file = File::create(es_out).map_err(|error| io_error(es_out, error))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = HdEncoder::with_pass_as(options, (pass, like), kept, preset)?;
    encoder.set_frame_count(frames);
    if let Some(scan) = scan {
        encoder.set_scan(scan)?;
    }
    let mut packets = PacketWriter::new(&mut writer, es_out);
    encode_range(
        (source, range_start, frames),
        (options, fields),
        &mut encoder,
        &mut packets,
        &mut |fraction| progress(from + fraction * span),
    )?;
    packets.flush()?;
    let mut units = packets.units;
    drop(writer);
    keep_to_the_buffer(
        (source, range_start, frames),
        (options, fields),
        es_out,
        &mut units,
    )?;
    write_h264_index(index_out, &units)?;
    Ok(())
}

/// M6.1665: the processor's H.264 of the `frames` pictures of `source` from `range_start` on, made to `out` (a stream and
/// its index) with the encoder's Balanced decisions, made again when it came out more than [`OVER_KEPT`] over its target,
/// between its first and last seconds too ([`over_in_the_middle`]), each kept when it is smaller: with the encoder's
/// Quality decisions at the target, then lower while it is still over ([`later_passes`]); when Quality made it no
/// smaller, lower with the same decisions, as a hardware encoder's is ([`over_pass_mean`]). Balanced
/// has a floor that a lower rate does not go under: 720p 59.94 of full-frame noise that changes every picture (ffmpeg's
/// `noise=alls=40:allf=t` over `testsrc2`) came out at 5.24 to 5.28 Mbit/s for targets of 1 to 5, and 5.12 at a
/// quantiser of 51; Quality made it 3.51 at a target of 3.5, and 1.15 at 51. The pictures of a photo panned with heavier
/// grain (`alls` 40 to 64) came out 1.2 to 3.6 times over at 3.5 Mbit/s; up to 32 they were within a hundredth at 3 to
/// 5 Mbit/s, and a video of such pictures among calmer ones (two minutes with 20 seconds of noise) keeps to its target as
/// a whole. Quality's parameter sets are Balanced's, so the groups that are encoded again later (to keep to the buffer,
/// around chapters) join it.
fn finer_pass(
    source: &Source,
    out: (&Path, &Path),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    (range_start, frames): (Tick, u64),
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<(), TranscodeError> {
    if options.codec != HdCodec::H264 || frames < 2 {
        return Ok(());
    }
    let written = fs::metadata(out.0).map_or(0, |meta| meta.len());
    let target = target_bytes(frames, options);
    if written == 0 || target == 0 || written as f64 <= target as f64 * OVER_KEPT {
        return Ok(());
    }
    // Only where the encoder did not keep to the rate between its first and last seconds.
    if !read_h264_index(out.1).is_ok_and(|units| over_in_the_middle(&units, options)) {
        return Ok(());
    }
    let pass_as = |preset: Preset| {
        move |mean: u32, again: (&Path, &Path), progress: &mut dyn FnMut(f32)| {
            let mut options = options.clone();
            options.target_kbps = (mean / 1000).max(1);
            cpu_pass(
                source,
                again,
                (&options, None, fields),
                (range_start, frames, preset),
                None,
                progress,
            )?;
            Ok(fs::metadata(again.0).ok().map(|meta| meta.len()))
        }
    };
    let (mean, max) = (
        options.target_kbps.saturating_mul(1000),
        options.max_kbps.saturating_mul(1000),
    );
    // The encoder's finer decisions at the target, then lower while it is still over (a short one came out up to 2.5 %
    // over at the target). (Made lower first with the same decisions, as a hardware encoder's is, each of the measured
    // ones whose middle was over came out over still, Balanced at its floor: a pass more for nothing.)
    // M6.1671: each pass in a third of the work, unless the drive has no room for the stream once more: it is kept as it
    // came out (M6.1679: and that is told).
    let Some(room) = room_again(out.0, written, target) else {
        progress(0.0, HdStep::KeptOver);
        return Ok(());
    };
    let smaller = |made: u64| made < written;
    let made = pass_again(
        &mut pass_as(Preset::Quality),
        (mean, &smaller),
        out,
        &mut |fraction| progress(fraction / 3.0, HdStep::Again),
    )?;
    drop(room);
    // (A pass of these is told as made again, and one the drive has no room for as kept over.)
    let mut later = |fraction: f32, step: HdStep| {
        let step = if step == HdStep::KeptOver {
            step
        } else {
            HdStep::Again
        };
        progress((1.0 + fraction * 2.0) / 3.0, step);
    };
    if let Some(made) = made {
        return later_passes(
            &mut pass_as(Preset::Quality),
            (mean, max, false, 0),
            (target, made),
            out,
            &mut later,
        );
    }
    // Made no smaller so: lower with the same decisions, as a hardware encoder's.
    later_passes(
        &mut pass_as(Preset::Balanced),
        (mean, max, false, 0),
        (target, written),
        out,
        &mut later,
    )
}

/// M6.1665: whether the groups of pictures of `units` (each from a keyframe on) but for those that start in its first
/// second or end in its last came out more than [`OVER_KEPT`] over their share of the target of `options`. Where the
/// encoder does not keep to its rate there, it does not anywhere (its floor); where only the first or the last pictures
/// took more, it keeps to it but for them, a little over as a whole, and is made as before: a short clip's first
/// pictures, a fade in (40 pictures of 1080p 23.976 at 35 Mbit/s, 6 % over), the first pictures of a photo under fine
/// grain (1080p at 3 Mbit/s, 1 % over), the last ones of a clip encoded as a picture more than its source has (M6.1650:
/// 720p at 9 Mbit/s, 4 % over). None left between: not.
fn over_in_the_middle(units: &[AccessUnit], options: &HdOptions) -> bool {
    // A second of pictures, rounded up.
    let second =
        usize::try_from(u64::from(options.fps_num).div_ceil(u64::from(options.fps_den.max(1))))
            .unwrap_or(usize::MAX);
    let keys = || {
        units
            .iter()
            .enumerate()
            .filter(|(_, unit)| unit.keyframe)
            .map(|(at, _)| at)
    };
    let from = keys().find(|&at| at >= second);
    let to = keys().rfind(|&at| at.saturating_add(second) <= units.len());
    let Some(middle) = from
        .zip(to)
        .and_then(|(from, to)| units.get(from..to))
        .filter(|middle| !middle.is_empty())
    else {
        return false;
    };
    let bytes: u64 = middle.iter().map(|unit| u64::from(unit.len)).sum();
    let target = target_bytes(u64::try_from(middle.len()).unwrap_or(u64::MAX), options);
    target > 0 && bytes as f64 > target as f64 * OVER_KEPT
}

/// M6.1709: whether the H.264 stream of `written` bytes, `frames` pictures and the access units `units`, made with
/// `options`, is one the processor's encode makes again for coming out over its target ([`finer_pass`]): more than
/// [`OVER_KEPT`] over it, between its first and last seconds too ([`over_in_the_middle`]). Of a stream in a cache, from
/// its size and its index alone: 0.1.0-alpha.31 and the versions before it kept such a stream as it came out, and a
/// build after them used it as it was (720p of noise at 3.5 Mbit/s: two titles' clips on the disc 1.36 and 1.50 times as
/// large as this version makes them).
#[must_use]
pub fn made_over_its_target(
    written: u64,
    (units, frames): (&[AccessUnit], u64),
    options: &HdOptions,
) -> bool {
    let target = target_bytes(frames, options);
    options.codec == HdCodec::H264
        && frames >= 2
        && written > 0
        && target > 0
        && written as f64 > target as f64 * OVER_KEPT
        && over_in_the_middle(units, options)
}

/// M6.1027: whether a Blu-ray player's buffer holds the H.264 access units `units`, encoded with `options`, at their maximum
/// bit rate: the ones that come late otherwise are encoded again ([`keep_h264_to_the_buffer`]).
#[must_use]
pub fn fits_the_buffer(units: &[AccessUnit], options: &HdOptions) -> bool {
    options.codec != HdCodec::H264 || player_buffer::fits(units, &[], buffer_of(options))
}

/// M6.1159: [`fits_the_buffer`] of the access units `units` of the stream in the file `es`, which also says which of an
/// interlaced stream's frames are two pictures: the picture behind such a frame may only be half as large.
#[must_use]
pub fn file_fits_the_buffer(es: &Path, units: &[AccessUnit], options: &HdOptions) -> bool {
    let mut file = None;
    units_fit_the_buffer(units, options, &mut |unit| unit_in(es, &mut file, unit))
}

/// M6.1159: [`file_fits_the_buffer`] of the stream `data`.
#[must_use]
pub fn data_fits_the_buffer(data: &[u8], units: &[AccessUnit], options: &HdOptions) -> bool {
    units_fit_the_buffer(units, options, &mut |unit| {
        player_buffer::bytes(data, unit).map(<[u8]>::to_vec)
    })
}

/// M6.1401: [`file_fits_the_buffer`] of a stream whose access units `read` gives, of which it asks for few.
#[must_use]
pub fn units_fit_the_buffer(
    units: &[AccessUnit],
    options: &HdOptions,
    read: &mut dyn FnMut(&AccessUnit) -> Option<Vec<u8>>,
) -> bool {
    let buffer = buffer_of(options);
    fits_the_buffer(units, options)
        && (options.codec != HdCodec::H264
            || player_buffer::fits(units, &buffer.firsts(units, read), buffer))
}

/// [`player_buffer::Buffer::firsts`] of the stream in the file `es`.
fn firsts_in(es: &Path, units: &[AccessUnit], options: &HdOptions) -> Vec<u32> {
    let mut file = None;
    buffer_of(options).firsts(units, &mut |unit| unit_in(es, &mut file, unit))
}

/// The bytes of `unit` in the file `es`, which `file` is once one was asked for.
fn unit_in(
    es: &Path,
    file: &mut Option<crate::read_trouble::ReadFile>,
    unit: &AccessUnit,
) -> Option<Vec<u8>> {
    if file.is_none() {
        *file = crate::read_trouble::open_file(es).ok();
    }
    read_unit(file.as_mut()?, unit.offset, unit.len).ok()
}

/// [`player_buffer::Buffer::firsts`] of the stream `data`.
fn firsts_of(data: &[u8], units: &[AccessUnit], options: &HdOptions) -> Vec<u32> {
    let mut read = |unit: &AccessUnit| player_buffer::bytes(data, unit).map(<[u8]>::to_vec);
    buffer_of(options).firsts(units, &mut read)
}

/// M6.1030: pictures of a title that a player's buffer does not hold in time ([`late_groups`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateGroups {
    /// The last access unit the buffer was full for.
    pub since: usize,
    /// The one that is not all there when it is decoded.
    pub unit: usize,
    /// The groups of pictures that have to get smaller for it to be, as the units they are.
    pub groups: Range<usize>,
}

/// M6.1030: the first of a title's access units `units`, from the one `from` on, that a player's buffer does not hold at the
/// maximum bit rate of `options`. (Each of a title's clips does by itself, as its encoder kept to the buffer: but one starts
/// as if it were full, and the clip before it may have left it empty.)
#[must_use]
pub fn late_groups(units: &[AccessUnit], options: &HdOptions, from: usize) -> Option<LateGroups> {
    player_buffer::late_groups(units, title_buffer(options)?, from)
}

/// M6.1030: how much of their size (1: all of it) the access units `range` of `units` may have for a player's buffer to hold
/// them in time, and for those behind them to be in time too.
#[must_use]
pub fn share_in_time(units: &[AccessUnit], options: &HdOptions, range: &Range<usize>) -> f64 {
    title_buffer(options).map_or(1.0, |buffer| {
        player_buffer::share_in_time(units, buffer, range)
    })
}

/// M6.1250: the most bits the access units `range` of `units` may take in all for a player's buffer to hold them, and those
/// behind them, in time at the maximum bit rate of `options`, as far as the buffer is not full meanwhile. `None` for a codec
/// this does not tell (HEVC).
#[must_use]
pub fn room_for(units: &[AccessUnit], options: &HdOptions, range: &Range<usize>) -> Option<u64> {
    let buffer = title_buffer(options)?;
    u64::try_from(player_buffer::room_for(units, buffer, range)).ok()
}

/// The buffer of a player for a title's clips encoded with `options`, each of whose pictures is as small as it has to be by
/// itself.
fn title_buffer(options: &HdOptions) -> Option<player_buffer::Buffer> {
    match options.codec {
        HdCodec::H264 => Some(buffer_of(options).alone()),
        HdCodec::Mpeg2 => {
            let (config, _) = mpeg2_config(options).ok()?;
            let bits = config.format.vbv_bits();
            Some(player_buffer::Buffer::of_mpeg2(bits, most_kbps(options)))
        }
        HdCodec::Hevc => None,
    }
}

/// The most kilobits that come a second of video encoded with `options`.
fn most_kbps(options: &HdOptions) -> u32 {
    let most = if options.mode == crate::RateMode::Cbr {
        options.target_kbps
    } else {
        options.max_kbps.max(options.target_kbps)
    };
    if options.codec == HdCodec::Mpeg2
        && matches!((options.width, options.height), (720, 480 | 576))
    {
        most.min(SD_MPEG2_MOST_KBPS)
    } else {
        most
    }
}

/// The buffer of a player for H.264 encoded with `options`.
fn buffer_of(options: &HdOptions) -> player_buffer::Buffer {
    let field = options
        .interlaced
        .then(|| i64::from(options.fps_den) * 45_000 / i64::from(options.fps_num.max(1)));
    player_buffer::Buffer::new(most_kbps(options), field, (options.width, options.height))
}

/// M6.1028: what [`transcode_h264_part`] does to its own encodes since M6.1027, to one in the files `out` from before:
/// encodes the pictures again that a player's buffer does not hold. `options` and `part` are those it was made with. Whether
/// there were any. The files say the same thing as each other after an error, too. Nothing is done to a stream of another
/// encoder than the processor's.
///
/// # Errors
///
/// When the input or the files cannot be read, or the files cannot be written.
pub fn keep_h264_to_the_buffer(
    input: &Path,
    (es, index): (&Path, &Path),
    options: &HdOptions,
    part: &HdPart,
) -> Result<bool, TranscodeError> {
    validate_options(options, false)?;
    let mut units = read_h264_index(index)?;
    if file_fits_the_buffer(es, &units, options) {
        return Ok(false);
    }
    let (source, _reading) = crate::readers::to_convert(input)?;
    let source = source
        .on_a_disc_of((options.fps_num, options.fps_den))
        .with_same_times();
    let (start, _) = source_range(source.info().duration, part.range);
    let frames = u64::try_from(units.len()).unwrap_or(u64::MAX);
    let fields = fields_from(&source, options);
    let before = units.clone();
    let kept = keep_to_the_buffer((&source, start, frames), (options, fields), es, &mut units);
    if units != before {
        write_h264_index(index, &units)?;
    }
    kept
}

/// Encodes the pictures again that a player's buffer does not hold of the H.264 stream of `units` in `es`, made of `frames`
/// pictures of `source` from `range_start` on ([`player_buffer`]), when the processor's encoder made it. Whether there were
/// any; `units` says what is in the file, after an error too.
fn keep_to_the_buffer(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    es: &Path,
    units: &mut Vec<AccessUnit>,
) -> Result<bool, TranscodeError> {
    use std::io::Read as _;
    if file_fits_the_buffer(es, units, options) || u64::try_from(units.len()) != Ok(frames) {
        return Ok(false);
    }
    let wrong = |error: std::io::Error| io_error(es, error);
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(es)
        .map_err(wrong)?;
    let kept = stream_top_first(fields, options);
    let set = {
        let mut first = vec![0; units.first().map_or(0, |unit| unit.len as usize)];
        file.read_exact(&mut first).map_err(wrong)?;
        crate::h264_hrd::parameter_set(&first)
    };
    if set.is_none() || set != Some(HdEncoder::parameter_set(options, kept)?) {
        return Ok(false);
    }
    let firsts = firsts_in(es, units, options);
    player_buffer::keep(
        units,
        firsts,
        buffer_of(options),
        &mut |pictures, quantiser| {
            let first = u64::try_from(pictures.start).unwrap_or(u64::MAX);
            let start = range_start.0.saturating_add(frame_tick(first, options)?.0);
            let count = u64::try_from(pictures.len()).unwrap_or(u64::MAX);
            let mut encoder = HdEncoder::at_quantiser(options, quantiser, kept)?;
            let mut data = Vec::new();
            let mut packets = PacketWriter::new(&mut data, es);
            packets.before = i64::try_from(first).unwrap_or(i64::MAX);
            encode_range(
                (source, Tick(start), count),
                (options, fields),
                &mut encoder,
                &mut packets,
                &mut |_| {},
            )?;
            let units = packets.units;
            Ok(Some(player_buffer::Made::of(data, units)))
        },
        &mut |place, data| put_in(&mut file, place, data).map_err(wrong),
    )
}

/// Puts `data` in the `place` of old pictures in `file`, and zeros in what is left of it.
fn put_in(file: &mut File, place: Range<u64>, data: &[u8]) -> std::io::Result<()> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let rest = place.end.saturating_sub(place.start);
    let rest = rest.saturating_sub(u64::try_from(data.len()).unwrap_or(u64::MAX));
    let _ = file.seek(SeekFrom::Start(place.start))?;
    file.write_all(data)?;
    let _ = std::io::copy(&mut std::io::repeat(0).take(rest), file)?;
    Ok(())
}

/// One pass of the hardware encoder `encoder` over the video into `es_out` and its index: the bytes of the stream.
fn hardware_pass(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    encoder: &mut HdEncoder,
    (es_out, index_out): (&Path, &Path),
    progress: &mut dyn FnMut(f32),
) -> Result<u64, TranscodeError> {
    let file = File::create(es_out).map_err(|error| io_error(es_out, error))?;
    let mut writer = BufWriter::new(file);
    let mut packets = PacketWriter::new(&mut writer, es_out);
    encode_range(
        (source, range_start, frames),
        (options, fields),
        encoder,
        &mut packets,
        progress,
    )?;
    packets.flush()?;
    write_h264_index(index_out, packets.units())?;
    Ok(packets.units().iter().map(|unit| u64::from(unit.len)).sum())
}

/// The bytes a stream of `frames` pictures takes at `options`' target.
fn target_bytes(frames: u64, options: &HdOptions) -> u64 {
    let bytes =
        u128::from(frames) * u128::from(options.target_kbps) * 1000 * u128::from(options.fps_den)
            / u128::from(options.fps_num.max(1))
            / 8;
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// A pass of a hardware encoder at an average (bit/s) into a stream and its index, reporting its progress: the bytes
/// written, `Ok(None)` when it cannot be made that way.
type PassAt<'a> =
    dyn FnMut(u32, (&Path, &Path), &mut dyn FnMut(f32)) -> Result<Option<u64>, TranscodeError> + 'a;

/// M12.47 / M6.1425: `pass` once more at the average `mean`, written beside `es_out` and `index_out` and put in their
/// place when `keep` takes its size: that size. A pass that fails (but for a stop) or is not kept leaves the stream as
/// it was (M6.1679: held meanwhile, so that another build does not take it away: [`StillUsed`]).
fn pass_again(
    pass: &mut PassAt<'_>,
    (mean, keep): (u32, &dyn Fn(u64) -> bool),
    (es_out, index_out): (&Path, &Path),
    progress: &mut dyn FnMut(f32),
) -> Result<Option<u64>, TranscodeError> {
    // M6.1671: as part files, which a later build takes away when a program that ended (closed, crashed, ended in the Task
    // Manager) left them (`disccraft_dvd::cache::remove_stale_parts`): `.second` beside them stayed in the cache for as
    // long as the project used its video, the size of the video each.
    let (es_again, index_again) = (
        disccraft_project::part_of(es_out),
        disccraft_project::part_of(index_out),
    );
    let forget = || {
        let _ = fs::remove_file(&es_again);
        let _ = fs::remove_file(&index_again);
    };
    // M6.1689: told where it begins, while the pass before is the one there (as large as it came out: what is kept over its
    // target for want of room notes so, `disccraft_bd`'s, for the room to make it again).
    progress(0.0);
    // M6.1679: the pass before stays the cache's while this one is made.
    let mut still = StillUsed::of(&[es_out, index_out]);
    let made = pass(mean, (&es_again, &index_again), &mut |fraction| {
        still.on();
        progress(fraction);
    });
    drop(still);
    let written = match made {
        Ok(Some(written)) if keep(written) => written,
        Err(error) if crate::stop_requested() => {
            forget();
            return Err(error);
        }
        _ => {
            forget();
            return Ok(None);
        }
    };
    // The index first: if it cannot be put in place, the stream before is still whole; once it is, the stream must
    // follow (an error otherwise, rather than an index of one pass beside the stream of the other).
    if disccraft_project::finish_file(&index_again, index_out).is_err() {
        forget();
        return Ok(None);
    }
    disccraft_project::finish_file(&es_again, es_out).map_err(|error| io_error(es_out, error))?;
    Ok(Some(written))
}

/// M6.1679: how often at most [`StillUsed`] makes the files it holds changed now.
const STILL_USED_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

/// M6.1679: the stream and index of the pass before (the cache's part files), held open while [`pass_again`] makes another
/// pass to take their place, and made changed now as it goes on (each [`STILL_USED_EVERY`] of its progress) and when let
/// go. Another build that starts meanwhile takes away what programs which ended left half made in the cache
/// (`disccraft_dvd::cache::remove_stale_parts`: on Windows a part file nobody has open that has not changed for a minute,
/// elsewhere one a day old), and took these, closed and unchanged for the minutes a pass of the processor takes: a pass
/// that was not kept left no stream to put in place, and the build failed. (Let go before the pass is put in their place:
/// on Windows a file held open is not replaced.)
struct StillUsed {
    files: Vec<File>,
    touched: std::time::Instant,
}

impl StillUsed {
    /// The files of `paths` that are there.
    fn of(paths: &[&Path]) -> Self {
        let files = (paths.iter())
            .filter_map(|path| fs::OpenOptions::new().write(true).open(path).ok())
            .collect();
        Self {
            files,
            touched: std::time::Instant::now(),
        }
    }

    /// Made changed now, if it is time to.
    fn on(&mut self) {
        if self.touched.elapsed() >= STILL_USED_EVERY {
            self.touch();
        }
    }

    fn touch(&mut self) {
        let now = std::time::SystemTime::now();
        for file in &self.files {
            let _ = file.set_modified(now);
        }
        self.touched = std::time::Instant::now();
    }
}

impl Drop for StillUsed {
    fn drop(&mut self) {
        self.touch();
    }
}

/// M6.1425: how many times at most a hardware encoder's H.264 is encoded again for coming out over its target.
const OVER_PASSES: usize = 2;

/// M12.47 / M6.1425: the passes of a hardware encoder's H.264 after its first, which wrote `written` bytes at the
/// average `mean` under the peak `max` (bit/s) for a target of `target` bytes: a two-pass's second (`two_pass`) when
/// the first came out off the target ([`second_pass_mean`]; it takes the first's place); then, as long as the stream is
/// over the target by more than a hundredth, once more lower ([`over_pass_mean`]; each kept when it is smaller). Up to
/// [`OVER_PASSES`] passes for being over, a two-pass's second among them when it was one. M6.1471: an average lower
/// than `floor` (bit/s; 0 for none) is held at it the first time ([`held_at`]). M6.1671: each tells its progress
/// (`progress`, with what it does): a two-pass's second in [`SECOND_SHARE`] of it, the passes for being over in equal
/// shares of the rest (the first of them told the whole and the others nothing, which stood at the end of the work for
/// as long as they took); and a pass for being over is not made when the drive has no room for one more stream of the
/// target ([`room_again`]; M6.1679: told as [`HdStep::KeptOver`]).
fn later_passes(
    pass: &mut PassAt<'_>,
    (mean, max, two_pass, floor): (u32, u32, bool, u32),
    (target, written): (u64, u64),
    out: (&Path, &Path),
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<(), TranscodeError> {
    let (mut mean, mut written) = (mean, written);
    let mut over_passes = OVER_PASSES;
    let over_from = if two_pass { SECOND_SHARE } else { 0.0 };
    if two_pass && let Some(second) = second_pass_mean(mean, max, target, written) {
        let second = held_at(second, mean, floor);
        if over_pass_mean(mean, target, written).is_some() {
            over_passes -= 1;
        }
        let made = pass_again(pass, (second, &|_| true), out, &mut |fraction| {
            progress(fraction * SECOND_SHARE, HdStep::Encoding);
        })?;
        if let Some(made) = made {
            (mean, written) = (second, made);
        }
    }
    // (`as`: two passes at most.)
    let share = (1.0 - over_from) / over_passes.max(1) as f32;
    for at in 0..over_passes {
        let Some(lower) = over_pass_mean(mean, target, written) else {
            break;
        };
        let Some(room) = room_again(out.0, written, target) else {
            // M6.1679: told, as the stream stays over its target.
            progress(over_from + share * at as f32, HdStep::KeptOver);
            break;
        };
        let lower = held_at(lower, mean, floor);
        let smaller = |made: u64| made < written;
        let from = over_from + share * at as f32;
        let made = pass_again(pass, (lower, &smaller), out, &mut |fraction| {
            progress(from + fraction * share, HdStep::Again);
        })?;
        drop(room);
        let Some(made) = made else {
            break;
        };
        (mean, written) = (lower, made);
    }
    Ok(())
}

/// M6.1671: the share of [`later_passes`]' progress a two-pass's second pass is told in (it was all of it); the passes made
/// again for being over, which most two-pass encodes have none of, share the rest.
const SECOND_SHARE: f32 = 0.9;

/// M6.1471: `lower` (bit/s), a later pass's average under the last pass's `mean`, held at `floor` when it would go
/// under it from over it: a short H.264 on NVIDIA's encoder ([`nvidia_short`]) made again lower is asked for no less
/// than the nine tenths of its target that its first pass asked for before, which came out as a whole within a
/// hundredth of the target where asking for 97 % came out 6 % to 7 % over (720p of 12 seconds, natural pictures):
/// made again just under the nine tenths, it came out 1.3 % under (and a little coarser) where nine tenths had come
/// out 0.7 % over.
fn held_at(lower: u32, mean: u32, floor: u32) -> u32 {
    if lower < floor && floor < mean {
        floor
    } else {
        lower
    }
}

/// M12.47: the hardware passes of an H.264 after the first, which wrote `written` bytes ([`later_passes`]): a
/// two-pass's second (`two_pass`), and (M6.1425) a one-pass's too when it came out over its target.
fn later_hardware_passes(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    (written, two_pass): (u64, bool),
    out: (&Path, &Path),
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<(), TranscodeError> {
    let kept = stream_top_first(fields, options);
    let first = hardware_config(options, HardwareCodec::H264, kept);
    let first_mean = first_hardware_mean(options, HardwareCodec::H264, frames);
    // M6.1471: a short one on NVIDIA's encoder: its peak down with a target at it, and nine tenths at the least.
    let short = nvidia_short(options, HardwareCodec::H264, frames, hardware_maker());
    let floor = if short { first.bitrate / 10 * 9 } else { 0 };
    let mut pass = |mean: u32, out: (&Path, &Path), progress: &mut dyn FnMut(f32)| {
        let Some(mut encoder) = HdEncoder::hardware_at_mean(options, (mean, short), kept) else {
            return Ok(None);
        };
        hardware_pass(
            (source, range_start, frames),
            (options, fields),
            &mut encoder,
            out,
            progress,
        )
        .map(Some)
    };
    later_passes(
        &mut pass,
        (first_mean, first.max_bitrate, two_pass, floor),
        (target_bytes(frames, options), written),
        out,
        progress,
    )
}

/// The average bit rate of a pass on the graphics card: the target (NVIDIA's encoder keeps to it, M12.54), or a later
/// pass's `mean` (M6.1761: of a constant rate too, made again lower for coming out over its target, whose peak is its
/// average: [`transcode_part`]).
fn gpu_config(options: &HdOptions, mean: Option<u32>, kept: Option<bool>) -> HardwareConfig {
    let mut config = hardware_config(options, HardwareCodec::H264, kept);
    if let Some(mean) = mean {
        // M6.1458: a target at its peak made again lower takes its peak down with it. NVIDIA's encoder codes an
        // average at its peak a few hundredths over it (12 seconds of noise at 35 Mbit/s: +3.9 %, and at 33.35 with
        // a peak of 33.35 +4.0 %), but one under its peak at a variable rate (33.35 or 34 with a peak of 35) 10 %
        // under, so a correction of the average alone came out 14 % under the target.
        if config.cbr || (mean < config.bitrate && config.bitrate >= config.max_bitrate) {
            config.max_bitrate = mean;
        }
        config.bitrate = mean;
    }
    config
}

/// `ticks` as 100 ns units.
pub(crate) fn ticks_to_100ns(ticks: Tick) -> i64 {
    i64::try_from(i128::from(ticks.0) * 10_000_000 / i128::from(TICKS_PER_SECOND))
        .unwrap_or(i64::MAX)
}

/// How much earlier than its time a picture counts as shown (100 ns): a millisecond, for times rounded in the file
/// (Matroska's are milliseconds).
const GPU_TIME_SLACK: i64 = 10_000;

/// M12.56: where a picture of `geometry` goes in a frame of `width` x `height` on the graphics card: its rectangle with
/// each edge on an even pixel (the chroma's), within the frame.
fn gpu_area(geometry: Geometry, width: u32, height: u32) -> [u32; 4] {
    let even = |value: u32| value & !1;
    let (x, y) = (even(geometry.x), even(geometry.y));
    let right = even(geometry.x.saturating_add(geometry.width).saturating_add(1)).min(even(width));
    let bottom =
        even(geometry.y.saturating_add(geometry.height).saturating_add(1)).min(even(height));
    [
        x,
        y,
        right.saturating_sub(x).max(2),
        bottom.saturating_sub(y).max(2),
    ]
}

/// M12.56: the stream's frames a picture is coded as, on the graphics card: as on the CPU's path, each frame shows
/// the source's picture at its time (the last one shown by then, [`GPU_TIME_SLACK`] early), so a picture is each frame
/// from its own time to the next picture's (none, one or several, at another frame rate), the first picture also the
/// frames before it and the last one every frame left. M6.785: with [`GpuSource::pairs`] the same of the stream's fields,
/// two a frame ([`GpuFrames::shows`]).
struct GpuFrames {
    /// The stream's first frame's time in the source (100 ns).
    start: i64,
    frames: u64,
    /// The frame rate, a frame being `den / num` seconds.
    rate: (u32, u32),
    /// A frame in whole 100 ns units: frame `n` is coded at `n` of them (the packets' times are divided by it again).
    frame: i64,
    /// How many of the [`GpuFrames::frames`] a coded one is made of: 1, or 2 when they are its fields.
    shows: u64,
    /// The frames given a picture so far.
    produced: u64,
}

impl GpuFrames {
    /// Frame `index`'s time in the source (100 ns).
    fn time(&self, index: u64) -> i64 {
        let offset = i128::from(index) * i128::from(self.rate.1) * 10_000_000
            / i128::from(self.rate.0.max(1));
        i64::try_from(i128::from(self.start) + offset).unwrap_or(i64::MAX)
    }

    /// The frames (their times in the stream, in [`GpuFrames::frame`]s) a picture is coded as, the next one shown at
    /// `next`.
    fn times(&mut self, next: Option<i64>) -> Vec<i64> {
        let mut times = Vec::new();
        while self.produced < self.frames
            && next
                .is_none_or(|next| self.time(self.produced).saturating_add(GPU_TIME_SLACK) < next)
        {
            times.push(
                i64::try_from(self.produced / self.shows.max(1))
                    .unwrap_or(i64::MAX)
                    .saturating_mul(self.frame),
            );
            self.produced += 1;
        }
        times
    }
}

/// The pictures of a source by their times: each is coded as the frames of [`GpuFrames::times`], once the next one is there.
struct ByTime {
    frames: GpuFrames,
    /// How many pictures there were.
    count: u64,
}

impl ByTime {
    /// What is coded of the last picture, the next one being shown at `next`.
    fn of_the_last(&mut self, next: Option<i64>) -> Vec<GpuShown> {
        let Some(last) = self.count.checked_sub(1) else {
            return Vec::new();
        };
        let picture = GpuPicture::Decoded(last);
        let times = self.frames.times(next).into_iter();
        times.map(|time| GpuShown { time, picture }).collect()
    }
}

impl GpuShows for ByTime {
    fn decoded(&mut self, time: i64, _: Vec<u8>) -> Result<Vec<GpuShown>, String> {
        let shown = self.of_the_last(Some(time));
        self.count = self.count.saturating_add(1);
        Ok(shown)
    }

    fn ended(&mut self) -> Result<Vec<GpuShown>, String> {
        Ok(self.of_the_last(None))
    }

    fn needed(&self) -> u64 {
        self.count.saturating_sub(1)
    }
}

/// M6.1166: what the card codes of a `source` with the `film` in it (its pictures of `shape`: [`FilmOnCard::new`]), for
/// `frames` pictures of the stream from `range_start`, each `frame` (100 ns) after the one before (with `pairs`, the two
/// fields of each).
fn film_on_card<'a>(
    (source, film, shape): (
        &'a Source,
        FilmPictures<Decoded>,
        ((u32, u32), Option<crate::deinterlace::Woven>),
    ),
    (range_start, frames, frame): (Tick, u64, i64),
    (options, pairs): (&'a HdOptions, bool),
) -> Option<FilmOnCard<'a>> {
    let rate = (options.fps_num, options.fps_den);
    // (As the processor's path asks for them: `frame_pair_planes`, `each_planes`.)
    let times = move |number: u64| {
        let (index, field) = if pairs {
            (number / 2, number % 2)
        } else {
            (number, 0)
        };
        if index >= frames {
            return None;
        }
        let time = Tick(
            frame_tick(index, options)
                .ok()?
                .0
                .saturating_add(range_start.0),
        );
        let time = if pairs {
            let [top, bottom] = crate::stream_fields::picture_times(source, time, rate);
            if field == 0 { top } else { bottom }
        } else {
            time
        };
        Some((i64::try_from(index).ok()?.saturating_mul(frame), time))
    };
    FilmOnCard::new(film, shape, (Box::new(times), source.looks_later()))
}

/// M12.55: `frames` pictures of `source` from `range_start` made on the graphics card ([`set_gpu_transcoder`]) into
/// `es_out` and its index, when the source goes there: H.264 or HEVC in an MP4 / QuickTime or Matroska file or (M12.59) a transport stream
/// ([`crate::coded_video`]; M12.57: turned as its file says, by the card), progressive, its first picture BT.709 at
/// 16–235 (M12.58: or in colours the processor's path renders through RGB, converted by a table of that conversion).
/// M12.56: scaled into its place in the frame (M12.70: by the processor's path's filters, [`GpuScale`]), the rest
/// black, as [`target_geometry`] fits it; each frame the source's picture shown at its time ([`GpuFrames`]:
/// another frame rate, but for mixed pictures, `frame_blend`); an interlaced format's frames coded as their two fields
/// (top first, as the CPU's path codes a progressive source). M12.60: an interlaced source whose fields stay apart, at
/// its own lines; M12.69: at others, or into a stream that does not keep its fields apart (a progressive one, another
/// rate), its frames made the moments of their fields there as the processor's path makes them ([`gpu_fields`]). Gives
/// the bytes written; `Ok(None)`: not a source for it. An error (the decoder or the encoder failing) leaves the video
/// to the other paths.
fn gpu_pass(
    (source, range_start, frames): (&Source, Tick, u64),
    options: &HdOptions,
    mean: Option<u32>,
    (es_out, index_out): (&Path, &Path),
    progress: &mut dyn FnMut(f32),
) -> Result<Option<u64>, TranscodeError> {
    let Some(factory) = gpu_transcoder() else {
        return Ok(None);
    };
    if options.codec != HdCodec::H264 || frames == 0 {
        return Ok(None);
    }
    let Some(rate) = source.info().video.as_ref().map(|video| video.frame_rate) else {
        return Ok(None);
    };
    let same_rate = rate.den != 0
        && i128::from(rate.num) * i128::from(options.fps_den)
            == i128::from(options.fps_num) * i128::from(rate.den);
    // Pictures mixed between two of the source's (Encore's frame blending) are made on the CPU.
    if !same_rate && options.rendering.frame_blend {
        return Ok(None);
    }
    // The first picture says the colours and the shape. M12.58: colours the processor's path renders through RGB
    // (HDR, BT.2020) go by a table of that conversion; those it converts in the planes stay there.
    let first = source.video_frame(range_start)?;
    // M6.1123: those of a film of more light than most are converted behind the source, and here by a table for its light.
    let coded_one = source.coded_picture(range_start)?;
    let (nits, samples) = match &coded_one {
        Some((nits, picture)) => (Some(*nits), picture),
        None => (None, &first),
    };
    let bits = match &samples.data {
        PixelData::Yuv8 {
            chroma: Chroma::C420,
            alpha: None,
            ..
        } => Some(8),
        PixelData::Yuv16 {
            chroma: Chroma::C420,
            alpha: None,
            bits,
            ..
        } => Some(*bits),
        _ => None,
    };
    // M6.1215: in the stream's colours (an SD stream's BT.601).
    let matrix = options.colours().conversion();
    let points = crate::colour_table::TABLE_POINTS;
    let colours = match crate::plane_colour::colour_map_to(samples.color, matrix) {
        Some(None) => None,
        // An HD stream's: BT.601 and full range on the processor (M12.55).
        Some(Some(_)) if matrix == filmcraft_color::Matrix::Bt709 => return Ok(None),
        // M6.1215: an SD stream's (most often of an HD source, BT.709) by a table of the map the processor makes.
        Some(Some(map)) => {
            let Some(bits) = bits else {
                return Ok(None);
            };
            let range = samples.color.range;
            let Some(table) = map.table(bits, range, points) else {
                return Ok(None);
            };
            Some(GpuColours {
                bits,
                points,
                table,
            })
        }
        None => {
            let Some(bits) = bits else {
                return Ok(None);
            };
            let Some(table) = crate::colour_table::colour_table(samples.color, bits, nits, matrix)
            else {
                return Ok(None);
            };
            Some(GpuColours {
                bits,
                points,
                table,
            })
        }
    };
    let Some(geometry) = target_geometry(
        first.width,
        first.height,
        first.par,
        options.width,
        (options.height, options.wide),
    ) else {
        return Ok(None);
    };
    let Some(mut coded) = crate::coded_video::CodedVideo::open(source.path()) else {
        return Ok(None);
    };
    // M12.60: an interlaced source whose fields stay apart goes as it is high (scaled across only), upright. M12.69:
    // at another height its fields are woven from their moments; one whose fields do not stay apart is made one moment
    // a picture, both as the processor's path does (M6.655, M6.662).
    let from = fields_from(source, options);
    let kept = stream_top_first(from, options);
    // M6.785: a progressive source, two of whose frames are woven into each coded; M6.956: or two moments of an
    // interlaced one of another rate.
    let pairs = matches!(from, Some(FieldsFrom::Frames | FieldsFrom::Moments));
    // M6.1316: the card weaves those the top field first; an NTSC SD Blu-ray's, the bottom one first, are made on the
    // processor.
    // M6.1332: and so are an interlaced source's fields turned round.
    if (pairs && kept == Some(false)) || turns_fields(from, options) {
        return Ok(None);
    }
    let area = gpu_area(geometry, options.width, options.height);
    let Some((fields, order)) = gpu_fields(
        (
            from.is_some() && !pairs,
            crate::deinterlace::field_order(source),
        ),
        (
            area[1] == 0 && area[3] == options.height && first.height == options.height,
            coded.turn == [1, 0, 0, 1],
            colours.is_some(),
        ),
    ) else {
        return Ok(None);
    };
    let mut moments = match (order, half_frame(rate)) {
        (Some(top_first), Some(half)) => Some(GpuMoments {
            top_first,
            half,
            from: ticks_to_100ns(range_start),
        }),
        (Some(_), None) => return Ok(None),
        (None, _) => None,
    };
    let shown = (first.width, first.height);
    let frame =
        (i64::from(options.fps_den) * 10_000_000 / i64::from(options.fps_num.max(1))).max(1);
    let Some(scale) = gpu_scale(
        shown,
        (area[2], area[3]),
        (fields || pairs, moments.is_some()),
    ) else {
        return Ok(None);
    };
    // M6.1166: a film in more pictures than its own is found in those that the card decodes, when they are as the processor's
    // path compares them: 8-bit ones, not turned, nor scaled by the decoder. (M6.1148: before, none went there.)
    let film = film_in::<Decoded>(source, options, from);
    let is_film = film.is_some();
    let film = film
        .filter(|_| {
            matches!(samples.data, PixelData::Yuv8 { .. })
                && coded_one.is_none()
                && coded.turn == [1, 0, 0, 1]
                && (scale.is_some() || shown == (area[2], area[3]))
                && !(pairs && moments.is_some())
        })
        .and_then(|film| {
            let fields = moments.as_ref().and(crate::deinterlace::Woven::of(source));
            film_on_card(
                (source, film, (shown, fields)),
                (range_start, frames, frame),
                (options, pairs),
            )
        });
    let lines = film.as_ref().and_then(FilmOnCard::lines);
    if is_film && lines.is_none() {
        return Ok(None);
    }
    // The first and the last time that the film is looked for at.
    let asked = film.as_ref().and_then(|film| {
        let fields = frames.saturating_mul(if pairs { 2 } else { 1 });
        Some((film.needs(0)?.0, film.needs(fields.saturating_sub(1))?.1))
    });
    if let (Some(moments), Some((first, _))) = (&mut moments, asked) {
        moments.from = first;
    }
    let place = GpuSource {
        codec: match coded.codec {
            crate::coded_video::CodedCodec::H264 => GpuSourceCodec::H264,
            crate::coded_video::CodedCodec::Hevc => GpuSourceCodec::Hevc,
        },
        shown,
        area,
        turn: coded.turn,
        colours,
        fields,
        pairs,
        moments,
        scale,
        film: lines.map(|(first, apart)| GpuFilm { first, apart }),
    };
    let Ok(mut gpu) = factory(&place, &gpu_config(options, mean, kept)) else {
        return Ok(None);
    };
    let start = ticks_to_100ns(range_start);
    let shows = if pairs { 2 } else { 1 };
    let planned = GpuFrames {
        start,
        frames: frames.saturating_mul(shows.into()),
        rate: (options.fps_num.saturating_mul(shows), options.fps_den),
        frame,
        shows: shows.into(),
        produced: 0,
    };
    let end = planned.time(planned.frames);
    let end = asked.map_or(end, |(_, last)| last.max(end));
    let mut shows: Box<dyn GpuShows + '_> = match film {
        Some(film) => Box::new(film),
        None => Box::new(ByTime {
            frames: planned,
            count: 0,
        }),
    };
    let file = File::create(es_out).map_err(|error| io_error(es_out, error))?;
    let mut writer = BufWriter::new(file);
    let mut packets = PacketWriter::new(&mut writer, es_out);
    let failed = |error: String| TranscodeError::Encode(format!("GPU transcode: {error}"));
    // The frames coded so far: one access unit each (no B pictures; a frame's two fields come in one).
    let written = |packets: &PacketWriter<'_, BufWriter<File>>| {
        u64::try_from(packets.units().len()).unwrap_or(u64::MAX)
    };
    let write = |made: Vec<HardwarePacket>,
                 packets: &mut PacketWriter<'_, BufWriter<File>>|
     -> Result<(), TranscodeError> {
        for packet in made {
            let pts = packet.pts.saturating_add(frame / 2) / frame;
            packets.write_packet(
                &Coded {
                    data: packet.data,
                    pts,
                    dts: pts,
                    keyframe: packet.key,
                },
                options,
            )?;
        }
        Ok(())
    };
    // Past the last frame's time, with a second for the pictures decoded ahead of their showing.
    let stop = end.saturating_add(10_000_000);
    while written(&packets) < frames {
        let Some((unit, time)) = coded.next().map_err(failed)? else {
            break;
        };
        if time > stop {
            break;
        }
        // M6.813: as the processor's path takes it.
        let time = source.own_time(time);
        let made = gpu.push(&unit, time, &mut *shows).map_err(failed)?;
        write(made, &mut packets)?;
        report_progress(progress, written(&packets), frames);
        crate::check_stop()?;
    }
    let made = gpu.finish(&mut *shows).map_err(failed)?;
    write(made, &mut packets)?;
    if written(&packets) != frames {
        return Err(failed(format!(
            "{} of {frames} pictures",
            written(&packets)
        )));
    }
    packets.flush()?;
    write_h264_index(index_out, packets.units())?;
    Ok(Some(
        packets.units().iter().map(|unit| u64::from(unit.len)).sum(),
    ))
}

/// M12.55: [`later_hardware_passes`] on the graphics card.
fn later_gpu_passes(
    (source, range_start, frames): (&Source, Tick, u64),
    options: &HdOptions,
    (written, two_pass): (u64, bool),
    out: (&Path, &Path),
    progress: &mut dyn FnMut(f32, HdStep),
) -> Result<(), TranscodeError> {
    let first = gpu_config(options, None, None);
    let mut pass = |mean: u32, out: (&Path, &Path), progress: &mut dyn FnMut(f32)| {
        gpu_pass(
            (source, range_start, frames),
            options,
            Some(mean),
            out,
            progress,
        )
    };
    later_passes(
        &mut pass,
        (first.bitrate, first.max_bitrate, two_pass, 0),
        (target_bytes(frames, options), written),
        out,
        progress,
    )
}

/// M12.69: how an interlaced source's pictures go on the graphics card ([`gpu_pass`]), from whether its fields stay
/// apart in the stream (`kept`, [`fields_from`]) and its field order (`order`: the top field first or not, none for a
/// progressive source); whether its pictures fill the frame's lines as they are (`same_lines`: as high as the frame
/// and placed at its top), are `upright` and have their colours `converted` by a table (M12.58). Gives whether the
/// frames keep their fields ([`GpuSource::fields`]) and, where the fields' moments are made ([`GpuSource::moments`]),
/// the field order: a progressive source as it is; fields that stay apart at their own lines woven as decoded
/// (M12.60), at others woven from their two moments ([`moment_planes`]); fields that do not stay apart one moment a
/// picture ([`crate::deinterlace::Woven`]). `None`: not on the card (fields turned, or made their moments in colours a
/// table converts).
fn gpu_fields(
    (kept, order): (bool, Option<bool>),
    (same_lines, upright, converted): (bool, bool, bool),
) -> Option<(bool, Option<bool>)> {
    match (kept, order) {
        (false, None) => Some((false, None)),
        _ if !upright => None,
        (true, _) if same_lines => Some((true, None)),
        (_, Some(top_first)) if !converted => Some((kept, Some(top_first))),
        _ => None,
    }
}

/// M12.70: how pictures `shown` large go into a place of `placed`'s size on the graphics card ([`GpuSource::scale`]): as
/// they are when they have its size (none), else scaled as the processor's path scales them, and so are the `moments` of
/// fields that stay apart (`fields`) at any size, their lines being woven. A picture of an odd size, which that path
/// renders through RGB, is left to the decoder's scaler (none too), but not a field's moment: `None`, not on the card.
fn gpu_scale(
    shown: (u32, u32),
    placed: (u32, u32),
    (fields, moments): (bool, bool),
) -> Option<Option<GpuScale>> {
    if shown == placed && !(fields && moments) {
        return Some(None);
    }
    let scale = GpuScale::new(shown, placed, fields);
    (scale.is_some() || !moments).then_some(scale)
}

/// M12.69: half a frame of `rate` in 100 ns (rounded down; none for a rate of no frames).
fn half_frame(rate: filmcraft_time::FrameRate) -> Option<i64> {
    let half = i128::from(rate.den) * 10_000_000 / (2 * i128::from(rate.num)).max(1);
    (rate.num > 0 && rate.den > 0)
        .then(|| i64::try_from(half).ok())
        .flatten()
}

impl HdOptions {
    /// Whether the stream's frames are two fields, shown one after the other: MPEG-2 at 29.97 or 25 frames a second, or
    /// H.264 coded as interlaced frames.
    #[must_use]
    pub fn has_fields(&self) -> bool {
        match self.codec {
            HdCodec::Mpeg2 => matches!(mpeg2_config(self), Ok((_, None))),
            HdCodec::H264 => self.interlaced,
            HdCodec::Hevc => false,
        }
    }
}

/// Whether the two fields of an HD stream's frames are two moments, and where they come from ([`FieldsFrom`]): the output
/// is interlaced (MPEG-2 at 29.97 or 25 frames a second, or H.264 coded as interlaced frames) and the source is
/// interlaced at the output's frame rate (M12.37, as a DVD's since M12.26; M12.42: one whose bottom field comes first,
/// DV's and some camcorders', too, the stream then marked so: each field is scaled from the lines of its own parity,
/// whichever comes first) or of another rate (progressive with about twice as many frames: M6.785; film and others whose
/// pictures fill no whole number of frames: M6.955; interlaced: M6.956); `None`: the frames are scaled whole.
pub(crate) fn fields_from(source: &Source, options: &HdOptions) -> Option<FieldsFrom> {
    options
        .has_fields()
        .then(|| FieldsFrom::of(source, (options.fps_num, options.fps_den)))
        .flatten()
}

/// Of a stream whose frames' fields are two moments (`fields`, [`fields_from`]), whether the top one comes first: an
/// interlaced source's own order at the stream's rate; M6.1316: fields made of pictures of their own times (a source of
/// another rate) the bottom one first on an NTSC SD Blu-ray ([`HdOptions::bottom_first`], as Encore makes them), else
/// the top one.
/// M6.1332: a preset's order, also of an interlaced source of the stream's rate ([`turns_fields`]).
fn stream_top_first(fields: Option<FieldsFrom>, options: &HdOptions) -> Option<bool> {
    fields.map(|from| {
        options
            .preset
            .field_top_first
            .unwrap_or_else(|| from.top_first_made(!options.bottom_first()))
    })
}

/// M6.1332: whether the fields of an interlaced source of the stream's rate (`fields`) are turned round
/// ([`crate::turned_fields`]): a preset chooses the other order.
fn turns_fields(fields: Option<FieldsFrom>, options: &HdOptions) -> bool {
    match fields {
        Some(FieldsFrom::Fields(own)) => options
            .preset
            .field_top_first
            .is_some_and(|top_first| top_first != own),
        _ => false,
    }
}

/// M6.1332: `planes` with their two fields in the other order ([`crate::turned_fields`]).
fn turned_planes(planes: &YuvPlanes) -> YuvPlanes {
    YuvPlanes {
        y: crate::turned_fields(&planes.y, planes.y_stride),
        u: crate::turned_fields(&planes.u, planes.uv_stride),
        v: crate::turned_fields(&planes.v, planes.uv_stride),
        y_stride: planes.y_stride,
        uv_stride: planes.uv_stride,
    }
}

/// One pass over `frames` pictures of `source` from `range_start`: each decoded, scaled and converted on a thread of
/// its own, a few ahead of `encoder`, whose packets go to `packets` (the encoder flushed at the end). `fields`: where the
/// two fields of a frame come from when they are two moments ([`fields_from`]).
fn encode_range<W: Write>(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    encoder: &mut HdEncoder,
    packets: &mut PacketWriter<'_, W>,
    progress: &mut dyn FnMut(f32),
) -> Result<(), TranscodeError> {
    let _room = DecodedRoom::of(needs(source, options))?;
    let _photo = photo_of(source);
    // M6.575: the hardware encoder's NV12 is packed on the decoding thread too.
    let packing = encoder.packing(options);
    each_planes(
        (source, range_start, frames),
        (options, fields),
        packing,
        &mut |frame_index, planes, packed| {
            encode_planes(encoder, (planes, packed), frame_index, options, packets)?;
            report_progress(progress, frame_index, frames);
            crate::check_stop()
        },
    )?;
    finish_encoder(encoder, options, packets)
}

/// M6.741: a one-pass VBR's scan ([`HdScan`]: MPEG-2's, M6.751 H.264's): the pictures [`encode_range`] will code,
/// made the same way, measured on small copies before the encoder codes them.
fn scan_range(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    progress: &mut dyn FnMut(f32),
) -> Result<HdScan, TranscodeError> {
    let _room = DecodedRoom::of(needs(source, options))?;
    let _photo = photo_of(source);
    let mut scan = HdScan::new(options, stream_top_first(fields, options))?;
    each_planes(
        (source, range_start, frames),
        (options, fields),
        None,
        &mut |frame_index, planes, _| {
            scan.push(planes, frame_index)?;
            report_progress(progress, frame_index, frames);
            crate::check_stop()
        },
    )?;
    Ok(scan)
}

/// What a conversion of `source` takes of the computer ([`encoder_memory`]).
fn needs(source: &Source, options: &HdOptions) -> Needs {
    Needs::of(
        source,
        Work::Hd,
        encoder_memory((options.width, options.height)),
    )
}

/// The memory of an encoder of pictures of `size` (width, height), bytes: about as much as 170 of them. M6.1563: a stretch
/// from 1080p H.264 to 1080p took 872 MiB with the pictures decoded ahead for it (two at a time 2.2 GiB, eight 7.3 GiB), where
/// 0.7 GB was counted, with 100 (M6.1050 measured 700 MB, and 1.6 GB from 4K to 720p, now counted 1.8 GB): on a computer of
/// 16 GB with 8 GB free, eight were encoded at a time, where the conversions are to take 6 GB.
pub(crate) fn encoder_memory((width, height): (u32, u32)) -> u64 {
    const PICTURES: u64 = 170;
    let picture = u64::from(width) * u64::from(height) * 3 / 2;
    picture.saturating_mul(PICTURES)
}

/// `frames` pictures of `source` from `range_start` to `picture`, in display order with their numbers: each decoded,
/// scaled and converted on a thread of its own, a few ahead of `picture`, and packed as `packing` asks (the hardware
/// encoder's NV12).
fn each_planes(
    (source, range_start, frames): (&Source, Tick, u64),
    (options, fields): (&HdOptions, Option<FieldsFrom>),
    packing: Option<(usize, usize)>,
    picture: &mut dyn FnMut(u64, &YuvPlanes, Option<&[u8]>) -> Result<(), TranscodeError>,
) -> Result<(), TranscodeError> {
    // The pictures are decoded, scaled and converted on a thread of their own, a few ahead of the encoder, so the
    // two overlap.
    let (sender, receiver) = std::sync::mpsc::sync_channel::<
        Result<(Arc<YuvPlanes>, Option<Arc<Vec<u8>>>), TranscodeError>,
    >(PIPELINE_DEPTH);
    std::thread::scope(|scope| -> Result<(), TranscodeError> {
        let _ = scope.spawn(move || {
            // M6.655: an interlaced source whose fields do not stay apart: each picture one field's moment. M6.662: one
            // whose fields stay apart, under "Use Maximum Render Quality": each frame with the frames around it, for
            // the moments of its two fields.
            // M6.956: one of another rate, each field the moment of one of its.
            let moments = fields == Some(FieldsFrom::Moments);
            // M6.1148: a film in a source of more pictures, its own pictures at their own times; M6.1154: or in the
            // fields of an interlaced one.
            let mut film = film_in(source, options, fields);
            let mut woven = (fields.is_none() || moments || options.rendering.max_quality)
                .then(|| crate::deinterlace::Woven::of(source))
                .flatten()
                .map(|woven| woven.with_film(film.take()));
            let mut made = [None, None];
            let mut last: Option<(Arc<YuvPlanes>, Option<Arc<Vec<u8>>>)> = None;
            // M6.1332: an interlaced source's fields in the other order than a preset's, turned round.
            let turns = turns_fields(fields, options);
            for frame_index in 0..frames {
                let planes = (|| {
                    // M6.1114: a photo is the same picture for all of its title (one of 48 megapixels was scaled again for
                    // every one of them).
                    if let Some(made) = last.as_ref().filter(|_| source.is_photo()) {
                        return Ok(made.clone());
                    }
                    let time = frame_tick(frame_index, options)?;
                    let time = Tick(time.0.saturating_add(range_start.0));
                    let planes = if fields == Some(FieldsFrom::Frames) {
                        frame_pair_planes((source, film.as_mut()), time, options, &mut made)?
                    } else if let Some(woven) = woven.as_mut().filter(|_| moments) {
                        Arc::new(moment_pair_planes(source, (woven, time), options)?)
                    } else if woven.is_some() || is_mixed(source, time, options) {
                        let kept = fields.is_some();
                        Arc::new(picture_planes(
                            source,
                            time,
                            options,
                            (kept, woven.as_mut(), Shrink::Sharp),
                        )?)
                    } else {
                        let place = (fields.is_some(), Shrink::Sharp);
                        let picture = picture_at(source, film.as_mut(), time)?;
                        made_once(&mut made, picture, |frame| {
                            frame_planes(frame, options, place)
                        })?
                    };
                    let planes = if turns {
                        Arc::new(turned_planes(&planes))
                    } else {
                        planes
                    };
                    let packed = match last.take() {
                        Some((before, packed)) if Arc::ptr_eq(&before, &planes) => packed,
                        _ => packing
                            .map(|size| nv12_of(&planes, size).map(Arc::new))
                            .transpose()?,
                    };
                    last = Some((Arc::clone(&planes), packed.clone()));
                    Ok((planes, packed))
                })();
                let failed = planes.is_err();
                // A closed channel: the encoder stopped (an error); nothing more to do.
                if sender.send(planes).is_err() || failed {
                    break;
                }
            }
        });
        // Owned by this closure, so an early return (an encode or write error, a stop) drops it: the decoding thread
        // blocked on a full channel then sees it closed and stops, instead of `scope` waiting for it forever (a
        // hang seen in the HD tests, M6.348).
        let receiver = receiver;
        for frame_index in 0..frames {
            let (planes, packed) = receiver
                .recv()
                .map_err(|_| TranscodeError::Encode("the decoder stopped early".to_string()))??;
            picture(
                frame_index,
                &planes,
                packed.as_ref().map(|packed| &packed[..]),
            )?;
        }
        Ok(())
    })
}

/// A source's picture and the stream's planes it was made.
type MadePlanes = (Arc<VideoFrame>, Arc<YuvPlanes>);

/// The planes `make` gives of `frame`, made once as long as it is one of the last two (`made`): a picture is shown again
/// where the source has fewer of them than the stream (film's in up to four fields: M6.955; M6.1114: in two or three
/// pictures of 720p).
fn made_once(
    made: &mut [Option<MadePlanes>; 2],
    frame: Arc<VideoFrame>,
    make: impl FnOnce(&VideoFrame) -> Result<YuvPlanes, TranscodeError>,
) -> Result<Arc<YuvPlanes>, TranscodeError> {
    let known = made.iter().flatten();
    if let Some((_, planes)) = known.into_iter().find(|made| Arc::ptr_eq(&made.0, &frame)) {
        return Ok(Arc::clone(planes));
    }
    let planes = Arc::new(make(&frame)?);
    made.rotate_left(1);
    made[1] = Some((frame, Arc::clone(&planes)));
    Ok(planes)
}

/// M6.1148: the pictures of the film in `source`, when it has one in more pictures than the film's ([`FilmPictures`]), for a
/// stream whose fields come from `fields`; none under Encore's frame blending, which mixes the source's.
fn film_in<S: Shots>(
    source: &Source,
    options: &HdOptions,
    fields: Option<FieldsFrom>,
) -> Option<FilmPictures<S>> {
    (!options.rendering.frame_blend)
        .then(|| FilmPictures::of(source, (options.fps_num, options.fps_den), fields))
        .flatten()
}

/// Whether the picture at `time` is two of `source`'s mixed (Encore's frame blending).
fn is_mixed(source: &Source, time: Tick, options: &HdOptions) -> bool {
    options.rendering.frame_blend && source.between(time).is_some()
}

/// M6.785: the interlaced stream's picture at `time` whose fields are those of a progressive `source` of another rate
/// ([`FieldsFrom::Frames`]): each made the stream's planes as a progressive picture (two frames mixed under Encore's
/// frame blending), the top field from the one shown at `time`, the bottom field from the one shown half a frame later
/// (M6.1316: the other way round on an NTSC SD Blu-ray, [`stream_top_first`]). `made`: the last two, which the next
/// fields show again (M6.955: film's pictures are in up to four).
fn frame_pair_planes(
    (source, mut film): (&Source, Option<&mut FilmPictures>),
    time: Tick,
    options: &HdOptions,
    made: &mut [Option<MadePlanes>; 2],
) -> Result<Arc<YuvPlanes>, TranscodeError> {
    let rate = (options.fps_num, options.fps_den);
    let times = crate::stream_fields::picture_times(source, time, rate);
    let mut planes = |time: Tick| {
        if is_mixed(source, time, options) {
            return picture_planes(source, time, options, (false, None, Shrink::Whole))
                .map(Arc::new);
        }
        let picture = picture_at(source, film.as_deref_mut(), time)?;
        made_once(made, picture, |frame| {
            whole_planes(frame, options, Shrink::Whole)
        })
    };
    let (first, second) = (planes(times[0])?, planes(times[1])?);
    if Arc::ptr_eq(&first, &second) {
        return Ok(first);
    }
    let [top, bottom] = crate::stream_fields::top_and_bottom(
        [first, second],
        stream_top_first(Some(FieldsFrom::Frames), options).unwrap_or(true),
    );
    woven_planes(&top, &bottom, options)
        .map(Arc::new)
        .ok_or_else(|| TranscodeError::Encode("two fields of different sizes".to_string()))
}

/// M6.956: the interlaced stream's picture at `time` whose fields are the moments of an interlaced source of another
/// rate (`woven`; [`FieldsFrom::Moments`]), each made the stream's planes as a progressive picture: the top field from
/// the one shown at `time`, the bottom field from the one shown half a frame later (M6.1316: the other way round on an
/// NTSC SD Blu-ray, [`stream_top_first`]).
fn moment_pair_planes(
    source: &Source,
    (woven, time): (&mut crate::deinterlace::Woven, Tick),
    options: &HdOptions,
) -> Result<YuvPlanes, TranscodeError> {
    let rate = (options.fps_num, options.fps_den);
    let times = crate::stream_fields::moments(time, rate, source.info().duration);
    let [first, second] = if options.rendering.frame_blend {
        times.map(|time| mixed_moment_planes(source, (woven, time), options))
    } else {
        let [top, bottom] = times.map(|time| woven.moment(source, time));
        let (top, bottom) = (top?, bottom?);
        let planes = |moment: &crate::deinterlace::Moment| {
            whole_planes(&moment.frame(), options, Shrink::Whole)
        };
        let (top, bottom) = rayon::join(|| planes(&top), || planes(&bottom));
        [top, bottom]
    };
    let [top, bottom] = crate::stream_fields::top_and_bottom(
        [first?, second?],
        stream_top_first(Some(FieldsFrom::Moments), options).unwrap_or(true),
    );
    woven_planes(&top, &bottom, options)
        .ok_or_else(|| TranscodeError::Encode("two fields of different sizes".to_string()))
}

/// M6.956: the stream's picture at `time` of an interlaced `source`, its moments mixed (Encore's frame blending,
/// [`crate::deinterlace::Woven::mixed`]).
fn mixed_moment_planes(
    source: &Source,
    (woven, time): (&mut crate::deinterlace::Woven, Tick),
    options: &HdOptions,
) -> Result<YuvPlanes, TranscodeError> {
    let rgb = woven.mixed(source, time, &|frame| render_rgb_frame(frame, options))?;
    rgb_to_yuv_as(&rgb, options, false)
}

/// `frame`, a whole picture, made the stream's: from its own planes ([`plane_planes_as`]), else on the graphics card or
/// rendered and converted.
fn whole_planes(
    frame: &VideoFrame,
    options: &HdOptions,
    shrink: Shrink,
) -> Result<YuvPlanes, TranscodeError> {
    if let Some(planes) = plane_planes_as(frame, options, (false, shrink)) {
        return Ok(planes);
    }
    if let Some(planes) = gpu_planes(frame, options) {
        return Ok(planes);
    }
    let rgb = render_rgb_frame(frame, options)?;
    rgb_to_yuv_as(&rgb, options, false)
}

/// `frame`, not mixed with another, made the stream's picture: whole ([`whole_planes`], smaller as `shrink` says) or its two
/// `fields` apart, then scaled field by field in its planes (M6.653, under "Use Maximum Render Quality") or rendered.
fn frame_planes(
    frame: &VideoFrame,
    options: &HdOptions,
    (fields, shrink): (bool, Shrink),
) -> Result<YuvPlanes, TranscodeError> {
    if !fields {
        return whole_planes(frame, options, shrink);
    }
    if options.rendering.max_quality
        && let Some(planes) = plane_planes_as(frame, options, (true, Shrink::Whole))
    {
        return Ok(planes);
    }
    rgb_to_yuv_as(&render_rgb_fields_frame(frame, options)?, options, true)
}

/// The stream's picture at `time` of `source`: made of the frame shown then ([`frame_planes`]) or of the moments of an
/// interlaced one (`woven`), or rendered of two mixed and converted.
fn picture_planes(
    source: &Source,
    time: Tick,
    options: &HdOptions,
    (fields, mut woven, shrink): (bool, Option<&mut crate::deinterlace::Woven>, Shrink),
) -> Result<YuvPlanes, TranscodeError> {
    if options.rendering.frame_blend
        && !fields
        && let Some(woven) = woven.as_deref_mut()
    {
        // M6.956: two moments mixed, not two frames of two moments each.
        return mixed_moment_planes(source, (woven, time), options);
    }
    if !is_mixed(source, time, options) {
        let Some(woven) = woven else {
            return frame_planes(&*source.video_frame(time)?, options, (fields, shrink));
        };
        if !fields {
            // M6.655: an interlaced picture whose fields do not stay apart, made the moment of the field shown at `time`.
            return whole_planes(&*woven.picture(source, time)?, options, shrink);
        }
        // M6.662: one whose fields stay apart, through their moments where its height changes.
        let top_first = woven.top_first();
        let (frame, around) = woven.around(source, time)?;
        let around = [around[0].as_deref(), around[1].as_deref()];
        return match moment_planes(&frame, around, top_first, options) {
            Some(planes) => Ok(planes),
            None => frame_planes(&frame, options, (true, shrink)),
        };
    }
    let rgb = crate::blend::picture_at(source, time, true, &|frame| {
        if fields {
            render_rgb_fields_frame(frame, options)
        } else {
            render_rgb_frame(frame, options)
        }
    })?;
    rgb_to_yuv_as(&rgb, options, fields)
}

/// M6.662: an interlaced `frame` whose fields stay apart, made the stream's picture of another height through its two
/// fields' moments ([`crate::deinterlace::both_moments`]): each made the stream's planes as a progressive picture
/// ([`plane_planes_as`], "Use Maximum Render Quality"'s filter), the output's top field from the top field's moment and its
/// bottom field from the other's. `None` (scaled a field at a time instead): the picture keeps its height in the frame,
/// or its planes are not taken. M6.790: a 4:2:2 picture (NTSC DV's too) at its own height too: its luma comes out as it
/// was, and its chroma lines are halved in each moment's whole picture, not in each field's lines alone.
fn moment_planes(
    frame: &VideoFrame,
    around: [Option<&VideoFrame>; 2],
    top_first: bool,
    options: &HdOptions,
) -> Option<YuvPlanes> {
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )?;
    if geometry.height == frame.height && !crate::plane_colour::has_full_chroma(frame) {
        return None;
    }
    let [top, bottom] = crate::deinterlace::both_moments(frame, around, top_first)?;
    // M6.767: by the kernel of the whole scale, as the lines of the two moments are woven.
    let (top, bottom) = rayon::join(
        || plane_planes_as(&top, options, (false, Shrink::Whole)),
        || plane_planes_as(&bottom, options, (false, Shrink::Whole)),
    );
    woven_planes(&top?, &bottom?, options)
}

/// The stream's picture whose top field is `top`'s and whose bottom field is `bottom`'s; none when the two are not
/// alike.
fn woven_planes(top: &YuvPlanes, bottom: &YuvPlanes, options: &HdOptions) -> Option<YuvPlanes> {
    if (top.y_stride, top.uv_stride) != (bottom.y_stride, bottom.uv_stride) {
        return None;
    }
    let lines = usize::try_from(options.height).ok()?;
    Some(YuvPlanes {
        y: crate::deinterlace::weave_lines(&top.y, &bottom.y, top.y_stride, lines)?,
        u: crate::deinterlace::weave_lines(&top.u, &bottom.u, top.uv_stride, lines / 2)?,
        v: crate::deinterlace::weave_lines(&top.v, &bottom.v, top.uv_stride, lines / 2)?,
        y_stride: top.y_stride,
        uv_stride: top.uv_stride,
    })
}

/// One RGB24 picture of `options`' size as an H.264 stream of a single IDR picture (an HD menu's still), at a
/// constant quantiser fine enough for text. With [`HdCodec::Mpeg2`], an MPEG-2 sequence of one I picture, ended by
/// its sequence end code.
pub fn encode_h264_still(rgb: &[u8], options: &HdOptions) -> Result<Vec<u8>, TranscodeError> {
    validate_options(options, false)?;
    let expected = usize::try_from(options.width)
        .ok()
        .and_then(|width| width.checked_mul(usize::try_from(options.height).ok()?))
        .and_then(|pixels| pixels.checked_mul(3));
    if expected != Some(rgb.len()) {
        return Err(TranscodeError::Unsupported(
            "still picture size mismatch".to_string(),
        ));
    }
    if options.codec == HdCodec::Mpeg2 {
        let (config, _) = mpeg2_config(options)?;
        let frame = mpeg2_frame(
            &rgb_to_yuv(rgb, options)?,
            config.format.coded_size(config.standard),
        )?;
        return mpeg2_encoder(options)?
            .encode_still(&frame, usize::MAX)
            .map_err(|error| TranscodeError::Encode(error.to_string()));
    }
    let planes = rgb_to_yuv(rgb, options)?;
    // M6.1159: a photograph full of detail can be more than a picture may be at the level: coarser then.
    let most = player_buffer::largest_first(options.width, options.height);
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    let mut quantiser = STILL_QP;
    loop {
        let data = still_at(&planes, options, quantiser)?;
        // (Some bytes more are the messages it gets on the disc.)
        if data.len().saturating_add(STILL_SPARE) <= most || quantiser >= COARSEST_QP {
            return Ok(data);
        }
        quantiser = quantiser.saturating_add(1);
    }
}

/// `planes` as one IDR picture at `quantiser`.
fn still_at(
    planes: &YuvPlanes,
    options: &HdOptions,
    quantiser: u8,
) -> Result<Vec<u8>, TranscodeError> {
    let mut config = encoder_config(options);
    config.rate = RateControl::Qp(quantiser);
    config.intra_only = true;
    config.bframes = 0;
    let mut encoder =
        Encoder::new(config).map_err(|error| TranscodeError::Encode(error.to_string()))?;
    let mut data = Vec::new();
    for packet in encoder
        .encode(&planes.frame(), 0)
        .map_err(|error| TranscodeError::Encode(error.to_string()))?
    {
        data.extend_from_slice(&packet.data);
    }
    for packet in encoder.flush() {
        data.extend_from_slice(&packet.data);
    }
    if data.is_empty() {
        return Err(TranscodeError::Encode("no picture was encoded".to_string()));
    }
    Ok(data)
}

/// An H.264 encoder fed RGB24 pictures one by one (an HD motion menu): the Annex B stream and its access units
/// (time stamps in 90 kHz from 0).
pub struct H264Frames {
    encoder: HdEncoder,
    options: HdOptions,
    /// Of pictures whose two fields are two moments, whether the top one comes first.
    top_first: Option<bool>,
    /// The stream, unless it goes into `file`.
    data: Vec<u8>,
    /// M6.1401: the file the stream is written to ([`H264Frames::into_file`]).
    file: Option<(BufWriter<File>, std::path::PathBuf)>,
    /// How long it is.
    written: u64,
    units: Vec<AccessUnit>,
    next: i64,
    /// The frame the encoder was started on.
    first: i64,
    /// The frames to start it again on, the next one last ([`H264Frames::set_gop_starts`]).
    restarts: Vec<i64>,
    /// All of them, the first one first.
    starts: Vec<i64>,
    /// The last picture pushed, as the encoder takes it.
    last: Option<YuvPlanes>,
    /// M6.1029: the quantiser of a part that is encoded again ([`H264Frames::finish_in_time`]).
    quantiser: Option<u8>,
    /// M6.1300: each access unit's presentation and decode time in frames from the stream's first.
    times: Vec<(i64, i64)>,
    /// M6.1588: the stream ended with [`H264Frames::push_rgb_to_end`]'s pictures, the encoder flushed.
    ended: bool,
}

#[cfg(test)]
thread_local! {
    /// M6.1588: the pictures [`H264Frames`] gave an encoder on this thread.
    static PICTURES_ENCODED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// M6.1588: [`H264Frames::push_rgb_to_end`] encodes each of its pictures on this thread.
    static EVERY_PICTURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// M6.1588: the pictures [`H264Frames`] gave an encoder on this thread (for tests).
#[cfg(test)]
pub(crate) fn pictures_encoded() -> u64 {
    PICTURES_ENCODED.with(std::cell::Cell::get)
}

/// M6.1588: whether [`H264Frames::push_rgb_to_end`] encodes each of its pictures on this thread (for tests: the stream
/// it writes otherwise).
#[cfg(test)]
pub(crate) fn encode_every_picture(every: bool) {
    EVERY_PICTURE.with(|cell| cell.set(every));
}

/// Counts a picture given to an encoder ([`pictures_encoded`]).
fn counted() {
    #[cfg(test)]
    PICTURES_ENCODED.with(|cell| cell.set(cell.get().saturating_add(1)));
}

/// The fewest frames between two starts of an encoder: two IDR pictures next to each other must tell themselves apart
/// (`idr_pic_id`), which two encoders' do not.
const RESTART_FRAMES: i64 = 2;

impl H264Frames {
    /// A new encoder for pictures of `options`' size and rate.
    ///
    /// # Errors
    ///
    /// When the options are out of range or the encoder cannot start.
    pub fn new(options: &HdOptions) -> Result<Self, TranscodeError> {
        Self::of_fields(options, None)
    }

    /// M6.815: [`H264Frames::new`] for pictures whose two fields are two moments, the top one first or not
    /// (`top_first`; `None`: whole pictures).
    ///
    /// # Errors
    ///
    /// When the options are out of range or the encoder cannot start.
    pub fn of_fields(options: &HdOptions, top_first: Option<bool>) -> Result<Self, TranscodeError> {
        validate_options(options, false)?;
        let encoder = HdEncoder::with_pass(options, (HdPass::Single, None), top_first)?;
        Ok(Self {
            encoder,
            top_first,
            options: options.clone(),
            data: Vec::new(),
            file: None,
            written: 0,
            units: Vec::new(),
            next: 0,
            first: 0,
            restarts: Vec::new(),
            starts: Vec::new(),
            last: None,
            quantiser: None,
            times: Vec::new(),
            ended: false,
        })
    }

    /// M6.802: starts a GOP on each of the frames `starts` (the slides of a slideshow, where a play item begins; a
    /// moving menu's loop point) as well as regularly. Before the first picture. An H.264 encoder starts its GOPs at
    /// their interval only: M6.875, it is started again on each of `starts`, as on each clip of a title (M6.804 had
    /// taken the interval that met the most of them; the other slides began up to a second early, with the end of the
    /// slide before, and after one shorter than that the whole slide came twice).
    ///
    /// # Errors
    ///
    /// When the options are out of range.
    pub fn set_gop_starts(&mut self, starts: &[u64]) -> Result<(), TranscodeError> {
        match &mut self.encoder {
            HdEncoder::Mpeg2(_, _, gops) => {
                let (config, _) = mpeg2_config(&self.options)?;
                **gops = HdGops::starting(config.gop_size, starts);
            }
            _ => {
                let starts = restart_frames(starts);
                self.restarts = starts.iter().rev().copied().collect();
                self.starts = starts;
            }
        }
        Ok(())
    }

    /// M6.1300: starts the stream on frame `first` of the show (the start of a section encoded alone, [`sections`]).
    pub(crate) fn start_at(&mut self, first: u64) {
        let first = i64::try_from(first).unwrap_or(i64::MAX);
        (self.first, self.next) = (first, first);
    }

    /// M6.1300: [`H264Frames::finish`], the access units' times in frames from the stream's first ([`sections`]).
    ///
    /// # Errors
    ///
    /// As [`H264Frames::finish`].
    pub(crate) fn finish_section(mut self) -> Result<sections::Section, TranscodeError> {
        for packet in &self.flushed()? {
            self.add(packet)?;
        }
        let units = self
            .units
            .iter()
            .zip(&self.times)
            .map(|(unit, (pts, dts))| sections::SectionUnit {
                len: unit.len,
                pts: pts.saturating_sub(self.first),
                dts: dts.saturating_sub(self.first),
                keyframe: unit.keyframe,
            })
            .collect();
        Ok(sections::Section {
            data: self.data,
            units,
        })
    }

    /// Ends the encoder's stream and starts another one on the next frame.
    fn restart(&mut self) -> Result<(), TranscodeError> {
        for packet in &self.flushed()? {
            self.add(packet)?;
        }
        self.encoder = self.started()?;
        self.first = self.next;
        Ok(())
    }

    /// A new encoder for the stream's next part.
    fn started(&self) -> Result<HdEncoder, TranscodeError> {
        match self.quantiser {
            Some(quantiser) => HdEncoder::at_quantiser(&self.options, quantiser, self.top_first),
            None => HdEncoder::with_pass(&self.options, (HdPass::Single, None), self.top_first),
        }
    }

    /// The encoder's last pictures, unless [`H264Frames::push_rgb_to_end`] ended the stream (they are in it).
    fn flushed(&mut self) -> Result<Vec<Coded>, TranscodeError> {
        if self.ended {
            return Ok(Vec::new());
        }
        self.encoder.flush()
    }

    /// Encodes the next picture (RGB24 of the encoder's size).
    ///
    /// # Errors
    ///
    /// When the picture has the wrong size or cannot be encoded, and [`TranscodeError::Stopped`] when the transcodes
    /// are asked to stop ([`H264Frames::push_again`]).
    pub fn push_rgb(&mut self, rgb: &[u8]) -> Result<(), TranscodeError> {
        self.hold_rgb(rgb)?;
        self.push_again()
    }

    /// Takes `rgb` (RGB24 of the encoder's size) as the picture to encode.
    fn hold_rgb(&mut self, rgb: &[u8]) -> Result<(), TranscodeError> {
        let expected = usize::try_from(self.options.width)
            .ok()
            .and_then(|width| width.checked_mul(usize::try_from(self.options.height).ok()?))
            .and_then(|pixels| pixels.checked_mul(3));
        if expected != Some(rgb.len()) {
            return Err(TranscodeError::Unsupported(
                "picture size mismatch".to_string(),
            ));
        }
        self.last = Some(rgb_to_yuv_as(rgb, &self.options, self.top_first.is_some())?);
        Ok(())
    }

    /// M6.1588: [`H264Frames::push_rgb`] of `rgb`, and [`H264Frames::push_again`] until it is there `count` times, the
    /// stream ending with them: nothing is pushed after them (the stream is finished). The black after a slideshow's last
    /// slide while its sound goes on. When the encoder starts on the first of them and they are many, the groups of
    /// pictures the encoder codes as the two before are written again at their own times instead of encoded, as a long
    /// black between clips ([`black`]): the stream is, byte for byte, the one of each of them encoded.
    ///
    /// # Errors
    ///
    /// When the picture has the wrong size or cannot be encoded.
    pub fn push_rgb_to_end(&mut self, rgb: &[u8], count: u64) -> Result<(), TranscodeError> {
        if count == 0 {
            return Ok(());
        }
        self.hold_rgb(rgb)?;
        if self.restarts.pop_if(|start| *start <= self.next).is_some() {
            self.restart()?;
        }
        let end = self
            .next
            .saturating_add(i64::try_from(count).unwrap_or(i64::MAX));
        // A stream of their own: from the encoder's first picture, with none of its starts among them.
        let alone = !self.ended
            && self.next == self.first
            && self.restarts.last().is_none_or(|start| *start >= end);
        #[cfg(test)]
        let alone = alone && !EVERY_PICTURE.with(std::cell::Cell::get);
        let group = u64::from(longest_gop(&self.options)).max(1);
        let copies = black::copies_of(count, group);
        if alone && copies > 0 && self.written_again(count, (copies, group))? {
            self.next = end;
            return Ok(());
        }
        for _ in 0..count {
            self.push_again()?;
        }
        Ok(())
    }

    /// [`H264Frames::push_rgb_to_end`]'s `count` pictures from the encoder's first, two groups of `group` written again
    /// `copies` times: whether they are. When they are not, nothing is written, and the encoder is started anew.
    fn written_again(
        &mut self,
        count: u64,
        (copies, group): (u64, u64),
    ) -> Result<bool, TranscodeError> {
        let planes = self
            .last
            .as_ref()
            .ok_or_else(|| TranscodeError::Encode("no picture to encode again".to_string()))?;
        let mut coded = Vec::new();
        for index in 0..black::encoded_of(count, copies, group) {
            crate::check_stop()?;
            let index = i64::try_from(index)
                .map_err(|_| TranscodeError::Unsupported("frame index too large".to_string()))?;
            counted();
            coded.extend(self.encoder.encode(planes, index, &self.options)?);
        }
        coded.extend(self.encoder.flush()?);
        let options = self.options.clone();
        if black::written_again(&coded, (copies, group), &options, &mut |picture| {
            self.add(picture)
        })? {
            self.ended = true;
            return Ok(true);
        }
        self.encoder = self.started()?;
        Ok(false)
    }

    /// M6.925: encodes the last picture given to [`H264Frames::push_rgb`] once more (a slide held for its time).
    ///
    /// # Errors
    ///
    /// When there has been none or it cannot be encoded, and [`TranscodeError::Stopped`] when the transcodes are asked
    /// to stop (M6.1631: an HD menu whose still picture plays under a sound was coded to its end).
    pub fn push_again(&mut self) -> Result<(), TranscodeError> {
        crate::check_stop()?;
        if self.ended {
            return Err(TranscodeError::Encode("the stream has ended".to_string()));
        }
        if self.restarts.pop_if(|start| *start <= self.next).is_some() {
            self.restart()?;
        }
        let frame = self.next.saturating_sub(self.first);
        let planes = self
            .last
            .as_ref()
            .ok_or_else(|| TranscodeError::Encode("no picture to encode again".to_string()))?;
        counted();
        let packets = self.encoder.encode(planes, frame, &self.options)?;
        self.next = self.next.saturating_add(1);
        for packet in &packets {
            self.add(packet)?;
        }
        Ok(())
    }

    /// Flushes the encoder: the stream and its access units.
    ///
    /// # Errors
    ///
    /// When a time stamp is out of range.
    pub fn finish(mut self) -> Result<(Vec<u8>, Vec<AccessUnit>), TranscodeError> {
        for packet in &self.flushed()? {
            self.add(packet)?;
        }
        Ok((self.data, self.units))
    }

    /// M6.1029: [`H264Frames::finish`], with the pictures encoded again that a Blu-ray player's buffer does not hold at the
    /// maximum bit rate ([`fits_the_buffer`]): `again` pushes those of a range of frames once more, into the encoder it is
    /// given. It may be asked several times.
    ///
    /// # Errors
    ///
    /// When a time stamp is out of range, or `again` fails.
    pub fn finish_in_time(
        self,
        again: &mut dyn FnMut(Range<u64>, &mut H264Frames) -> Result<(), TranscodeError>,
    ) -> Result<(Vec<u8>, Vec<AccessUnit>), TranscodeError> {
        let (options, top_first, starts) =
            (self.options.clone(), self.top_first, self.starts.clone());
        let (data, units) = self.finish()?;
        in_time((data, units), (&options, top_first, &starts), again)
    }

    /// M6.1401: writes the stream to the file `es` as it is encoded, before the first picture: a long menu's is not in memory
    /// whole. [`H264Frames::finish_in_file`] ends it.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn into_file(self, es: &Path) -> Result<Self, TranscodeError> {
        let file = File::create(es).map_err(|error| io_error(es, error))?;
        Ok(Self {
            file: Some((BufWriter::with_capacity(1 << 20, file), es.to_path_buf())),
            ..self
        })
    }

    /// M6.1401: [`H264Frames::finish_in_time`] of a stream that is written [into a file](H264Frames::into_file): its access
    /// units. Behind those encoded again there may be some zeros that are in no unit.
    ///
    /// # Errors
    ///
    /// As [`H264Frames::finish_in_time`], and when the file cannot be written.
    pub fn finish_in_file(
        mut self,
        again: &mut dyn FnMut(Range<u64>, &mut H264Frames) -> Result<(), TranscodeError>,
    ) -> Result<Vec<AccessUnit>, TranscodeError> {
        for packet in &self.flushed()? {
            self.add(packet)?;
        }
        let Some((mut writer, es)) = self.file.take() else {
            return Err(TranscodeError::Encode("no file to end".to_string()));
        };
        writer.flush().map_err(|error| io_error(&es, error))?;
        drop(writer);
        let (options, mut units) = (&self.options, self.units);
        if file_fits_the_buffer(&es, &units, options) {
            return Ok(units);
        }
        let firsts = firsts_in(&es, &units, options);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(&es)
            .map_err(|error| io_error(&es, error))?;
        let _ = player_buffer::keep(
            &mut units,
            firsts,
            buffer_of(options),
            &mut |pictures, quantiser| {
                encoded_again(
                    (pictures, quantiser),
                    (options, self.top_first, &self.starts),
                    again,
                )
            },
            &mut |place, made| put_in(&mut file, place, made).map_err(|error| io_error(&es, error)),
        )?;
        Ok(units)
    }

    fn add(&mut self, packet: &Coded) -> Result<(), TranscodeError> {
        let offset = self.written;
        let len = u32::try_from(packet.data.len())
            .map_err(|_| TranscodeError::Unsupported("packet too large".to_string()))?;
        let (pts, dts) = (
            packet.pts.saturating_add(self.first),
            packet.dts.saturating_add(self.first),
        );
        match &mut self.file {
            Some((writer, es)) => writer
                .write_all(&packet.data)
                .map_err(|error| io_error(es, error))?,
            None => self.data.extend_from_slice(&packet.data),
        }
        self.written = self.written.saturating_add(u64::from(len));
        self.units.push(AccessUnit {
            offset,
            len,
            pts: frame_time_to_90k(pts, &self.options)?,
            dts: frame_time_to_90k(dts, &self.options)?,
            keyframe: packet.keyframe,
        });
        self.times.push((pts, dts));
        Ok(())
    }
}

/// M6.1300: the frames an H.264 or HEVC stream's encoder is started again on (M6.875), of the frames `starts` (a show's
/// slides): in order, none on the first frame and none fewer than [`RESTART_FRAMES`] after the one before.
pub(crate) fn restart_frames(starts: &[u64]) -> Vec<i64> {
    let mut starts: Vec<i64> = starts
        .iter()
        .filter_map(|start| i64::try_from(*start).ok())
        .collect();
    starts.sort_unstable();
    let mut before = 0_i64;
    starts.retain(|start| {
        let kept = *start >= before.saturating_add(RESTART_FRAMES);
        if kept {
            before = *start;
        }
        kept
    });
    starts
}

/// M6.1029: the stream `data` of access units `units` with the pictures encoded again that a Blu-ray player's buffer does
/// not hold at `options`' maximum bit rate ([`fits_the_buffer`]), from an encoder started again on the frames `starts` with
/// `top_first`'s fields: `again` pushes those of a range of frames once more, into the encoder it is given. It may be
/// asked several times. M6.1300: also of a show's sections encoded one by one ([`sections`]).
pub(crate) fn in_time(
    (mut data, mut units): (Vec<u8>, Vec<AccessUnit>),
    (options, top_first, starts): (&HdOptions, Option<bool>, &[i64]),
    again: &mut dyn FnMut(Range<u64>, &mut H264Frames) -> Result<(), TranscodeError>,
) -> Result<(Vec<u8>, Vec<AccessUnit>), TranscodeError> {
    if data_fits_the_buffer(&data, &units, options) {
        return Ok((data, units));
    }
    let firsts = firsts_of(&data, &units, options);
    let _ = player_buffer::keep(
        &mut units,
        firsts,
        buffer_of(options),
        &mut |pictures, quantiser| {
            encoded_again((pictures, quantiser), (options, top_first, starts), again)
        },
        &mut |place, made| {
            let start = usize::try_from(place.start).ok();
            let old = start
                .zip(usize::try_from(place.end).ok())
                .and_then(|(start, end)| data.get_mut(start..end))
                .ok_or_else(|| TranscodeError::Unsupported("stream too large".to_string()))?;
            for (old, new) in old.iter_mut().zip(made) {
                *old = *new;
            }
            Ok(())
        },
    )?;
    // The units one after another again, without what is left of the old ones behind the new.
    let mut whole = Vec::with_capacity(data.len());
    for unit in &mut units {
        let start = usize::try_from(unit.offset).unwrap_or(usize::MAX);
        let end = start.saturating_add(usize::try_from(unit.len).unwrap_or(usize::MAX));
        unit.offset = u64::try_from(whole.len()).unwrap_or(u64::MAX);
        whole.extend_from_slice(data.get(start..end).unwrap_or_default());
    }
    Ok((whole, units))
}

/// The `pictures` of a stream encoded again at `quantiser`, from an encoder started again on the frames `starts` with
/// `top_first`'s fields: `again` pushes them.
fn encoded_again(
    (pictures, quantiser): (Range<usize>, u8),
    (options, top_first, starts): (&HdOptions, Option<bool>, &[i64]),
    again: &mut dyn FnMut(Range<u64>, &mut H264Frames) -> Result<(), TranscodeError>,
) -> Result<Option<player_buffer::Made>, TranscodeError> {
    let frame = |picture: usize| i64::try_from(picture).unwrap_or(i64::MAX);
    let (first, end) = (frame(pictures.start), frame(pictures.end));
    let mut part = H264Frames::of_fields(options, top_first)?;
    part.encoder = HdEncoder::at_quantiser(options, quantiser, top_first)?;
    part.quantiser = Some(quantiser);
    (part.first, part.next) = (first, first);
    let inside = starts
        .iter()
        .filter(|start| **start > first && **start < end);
    part.restarts = inside.rev().copied().collect();
    again(first.unsigned_abs()..end.unsigned_abs(), &mut part)?;
    let (data, units) = part.finish()?;
    Ok(Some(player_buffer::Made::of(data, units)))
}

/// Quantiser of an HD still: low, as a menu has text and is looked at for long. M6.816: 14, at which a photograph's luma
/// comes back 3 dB closer than at the 18 of before, in a picture of some 0.5 MB (1 MB, full of detail); coarser when it is
/// more than a picture may be (M6.1159).
const STILL_QP: u8 = 14;
/// The coarsest quantiser of H.264.
const COARSEST_QP: u8 = 51;
/// The bytes left for the messages of an HD still ([`crate::h264_hrd`]).
const STILL_SPARE: usize = 256;

/// Read an index written by `transcode_h264`.
pub fn read_h264_index(path: &Path) -> Result<Vec<AccessUnit>, TranscodeError> {
    let metadata = fs::metadata(path).map_err(|error| io_error(path, error))?;
    let file_size = usize::try_from(metadata.len())
        .map_err(|_| TranscodeError::Unsupported("index file too large".to_string()))?;
    if file_size < INDEX_HEADER_SIZE {
        return Err(TranscodeError::Unsupported(
            "index file is truncated".to_string(),
        ));
    }

    let bytes = fs::read(path).map_err(|error| io_error(path, error))?;
    if !bytes.starts_with(MAGIC) {
        return Err(TranscodeError::Unsupported("bad index magic".to_string()));
    }

    let count = read_u32_at(&bytes, 4)?;
    let count_usize = usize::try_from(count)
        .map_err(|_| TranscodeError::Unsupported("index count too large".to_string()))?;
    let expected = INDEX_HEADER_SIZE
        .checked_add(
            count_usize
                .checked_mul(INDEX_ENTRY_SIZE)
                .ok_or_else(|| TranscodeError::Unsupported("index size overflow".to_string()))?,
        )
        .ok_or_else(|| TranscodeError::Unsupported("index size overflow".to_string()))?;
    if bytes.len() != expected {
        return Err(TranscodeError::Unsupported(
            "index size mismatch".to_string(),
        ));
    }

    let mut units = Vec::with_capacity(count_usize);
    let entries = bytes
        .get(INDEX_HEADER_SIZE..)
        .ok_or_else(|| TranscodeError::Unsupported("index entries missing".to_string()))?;
    for entry in entries.as_chunks::<INDEX_ENTRY_SIZE>().0 {
        units.push(parse_entry(entry)?);
    }
    if units.len() != count_usize {
        return Err(TranscodeError::Unsupported(
            "index entry count mismatch".to_string(),
        ));
    }
    Ok(units)
}

/// An access unit an index says is `len` bytes long at `offset` of `file`. M6.997: the bytes are taken as the file gives
/// them; of a damaged index's length of up to 4 GB, so much memory was asked for first.
///
/// # Errors
///
/// When the file cannot be read, or ends before the unit does; M6.1573: and when the unit is longer than a picture coded
/// for a disc can be ([`crate::sample_sizes::MOST_CODED`]).
pub fn read_unit<F: std::io::Read + std::io::Seek>(
    file: &mut F,
    offset: u64,
    len: u32,
) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, SeekFrom};
    /// Longer than nearly every picture on a disc.
    const USUAL: u32 = 1 << 20;
    if len > crate::sample_sizes::MOST_CODED {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a picture of {len} bytes at {offset}: the file is damaged"),
        ));
    }
    let _ = file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::with_capacity(len.min(USUAL) as usize);
    let read = file.take(u64::from(len)).read_to_end(&mut bytes)?;
    if read < len as usize {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            format!("the file ends within the {len} bytes at {offset}"),
        ));
    }
    Ok(bytes)
}

/// Validate HD options. M6.1250: the target may be above the peak when `over` (a chapter's group encoded again in two passes,
/// [`HdPart::like`], M6.1260: [`HdPart::like_pictures`]).
fn validate_options(options: &HdOptions, over: bool) -> Result<(), TranscodeError> {
    if options.width == 0
        || options.height == 0
        || !options.width.is_multiple_of(2)
        || !options.height.is_multiple_of(2)
        || options.width > MAX_DIMENSION
        || options.height > MAX_DIMENSION
    {
        return Err(TranscodeError::Unsupported(
            "width and height must be even and <= 4096".to_string(),
        ));
    }
    if options.fps_num == 0 || options.fps_den == 0 {
        return Err(TranscodeError::Unsupported(
            "frame rate must be positive".to_string(),
        ));
    }
    if options.target_kbps == 0
        || options.max_kbps == 0
        || (options.target_kbps > options.max_kbps && !over)
    {
        return Err(TranscodeError::Unsupported(
            "bitrate must be positive and target <= max".to_string(),
        ));
    }
    Ok(())
}

/// Compute output frame count from source duration.
fn frame_count(duration: Tick, options: &HdOptions) -> Result<u64, TranscodeError> {
    let ticks = u128::try_from(duration.0)
        .map_err(|_| TranscodeError::Unsupported("duration is negative".to_string()))?;
    let ticks_per_second = u128::try_from(TICKS_PER_SECOND)
        .map_err(|_| TranscodeError::Unsupported("tick rate is invalid".to_string()))?;
    let numerator = ticks
        .checked_mul(u128::from(options.fps_num))
        .ok_or_else(|| TranscodeError::Unsupported("frame count overflow".to_string()))?;
    let denominator = ticks_per_second
        .checked_mul(u128::from(options.fps_den))
        .ok_or_else(|| TranscodeError::Unsupported("frame count overflow".to_string()))?;
    if denominator == 0 {
        return Err(TranscodeError::Unsupported(
            "frame count denominator is zero".to_string(),
        ));
    }
    // The nearest frame: a 6.0 s clip at 23.976 is 144 frames (143.86), all of the source.
    let count = if numerator == 0 {
        1
    } else {
        numerator.saturating_add(denominator / 2) / denominator
    };
    u64::try_from(count)
        .map_err(|_| TranscodeError::Unsupported("frame count too large".to_string()))
}

/// Compute the source tick for output frame `index`.
pub(crate) fn frame_tick(index: u64, options: &HdOptions) -> Result<Tick, TranscodeError> {
    let ticks_per_second = u128::try_from(TICKS_PER_SECOND)
        .map_err(|_| TranscodeError::Unsupported("tick rate is invalid".to_string()))?;
    let numerator = u128::from(index)
        .checked_mul(ticks_per_second)
        .and_then(|value| value.checked_mul(u128::from(options.fps_den)))
        .ok_or_else(|| TranscodeError::Unsupported("frame time overflow".to_string()))?;
    let denominator = u128::from(options.fps_num);
    if denominator == 0 {
        return Err(TranscodeError::Unsupported(
            "frame rate is zero".to_string(),
        ));
    }
    let ticks = numerator / denominator;
    let ticks_i64 = i64::try_from(ticks)
        .map_err(|_| TranscodeError::Unsupported("frame time too large".to_string()))?;
    Ok(Tick(ticks_i64))
}

/// Convert a frame-count time to 90 kHz units, rounding down.
fn frame_time_to_90k(frames: i64, options: &HdOptions) -> Result<i64, TranscodeError> {
    let numerator = i128::from(frames)
        .checked_mul(90_000)
        .and_then(|value| value.checked_mul(i128::from(options.fps_den)))
        .ok_or_else(|| TranscodeError::Unsupported("90 kHz time overflow".to_string()))?;
    let denominator = i128::from(options.fps_num);
    if denominator == 0 {
        return Err(TranscodeError::Unsupported(
            "frame rate is zero".to_string(),
        ));
    }
    let value = numerator.div_euclid(denominator);
    i64::try_from(value)
        .map_err(|_| TranscodeError::Unsupported("90 kHz time out of range".to_string()))
}

/// M6.751: [`encoder_config`] for pictures whose two fields were taken at different moments, the top one first or not
/// (`fields`, [`fields_from`]).
fn h264_config(options: &HdOptions, fields: Option<bool>) -> EncoderConfig {
    let mut config = encoder_config(options);
    // (M6.1313: the top one first is said too, the order of the others being the bottom one's on an NTSC SD Blu-ray.)
    if let Some(top_first) = fields {
        config.interlaced = Some(field_order(top_first));
    }
    config
}

/// The order of an interlaced H.264 stream's fields: the top one first or not.
fn field_order(top_first: bool) -> craft_video::h264::FieldOrder {
    if top_first {
        craft_video::h264::FieldOrder::TopFirst
    } else {
        craft_video::h264::FieldOrder::BottomFirst
    }
}

/// Build encoder configuration from HD options.
fn encoder_config(options: &HdOptions) -> EncoderConfig {
    let mut config = EncoderConfig::new(
        options.width,
        options.height,
        options.fps_num,
        options.fps_den,
    );
    config.profile = Profile::High;
    config.preset = Preset::Balanced;
    config.rate = if options.mode == crate::RateMode::Cbr {
        // CBR: the target is also the peak.
        RateControl::Cbr {
            kbps: options.target_kbps,
        }
    } else {
        RateControl::Vbr {
            target_kbps: options.target_kbps,
            max_kbps: options.max_kbps,
        }
    };
    config.keyint = keyint(options);
    // M6.1328: an asset's own M.
    config.bframes = options.preset.b_frames(2);
    config.slices = 4;
    config.aud = true;
    config.level = Some(41);
    config.format = PacketFormat::AnnexB;
    if options.interlaced {
        // M6.1313: an NTSC SD Blu-ray's the bottom field first, as Encore's.
        config.interlaced = Some(field_order(!options.bottom_first()));
    }
    // 1440 x 1080 is shown 16:9: its pixels are 4:3 wide (M10.40; the VUI's sample aspect ratio). M6.1313: an SD
    // frame's are the format's ([`stream_sample_aspect`]).
    let (wide, tall) = stream_sample_aspect(options.width, options.height, options.wide);
    config.sar = (
        u16::try_from(wide).unwrap_or(1),
        u16::try_from(tall).unwrap_or(1),
    );
    // M6.1215: the colours the pictures are made in (an SD stream's BT.601; the encoder's own BT.709 otherwise). M6.1226:
    // and an SD stream's video format, NTSC or PAL, as NVENC writes it; HD leaves the encoder's own (5, unspecified).
    let colours = options.colours();
    config.color = craft_video::h264::ColorConfig {
        primaries: colours.primaries,
        transfer: colours.transfer,
        matrix: colours.matrix,
        full_range: false,
    };
    config.video_format =
        (colours.video_format != StreamColours::HD.video_format).then_some(colours.video_format);
    config
}

/// The frames from one key frame to the next: a second's, rounded to a frame ([`second_of`]); M6.1328: an asset's own N
/// (but HEVC's), no longer than a Blu-ray takes ([`bd_most_gop`]).
fn keyint(options: &HdOptions) -> u32 {
    match options.preset.gop.n {
        Some(n) if options.codec != HdCodec::Hevc => u32::from(n.max(1)).min(bd_most_gop(options)),
        _ => second_of(options),
    }
}

/// M6.1328: the longest GOP (frames) a Blu-ray takes of `options`' stream: a second of its frames, two of H.264 whose peak
/// is 15 Mbit/s or less ([`disccraft_project::bd_gop_most`]).
fn bd_most_gop(options: &HdOptions) -> u32 {
    let slow = options.codec == HdCodec::H264 && options.max_kbps <= 15_000;
    disccraft_project::bd_gop_most((options.fps_num, options.fps_den), slow)
}

/// M6.1328: the longest GOP (frames) of an encode of `options`: MPEG-2's (under a second, or an asset's own N) and H.264's
/// and HEVC's key frame distance ([`keyint`]), for what encodes a part of it again ([`HdPart`]).
#[must_use]
pub fn longest_gop(options: &HdOptions) -> u32 {
    match options.codec {
        HdCodec::Mpeg2 => mpeg2_config(options).map_or_else(
            |_| mpeg2_gop(second_of(options)),
            |(config, _)| u32::from(config.gop_size),
        ),
        HdCodec::H264 | HdCodec::Hevc => keyint(options),
    }
}

/// A second of `options`' frames, rounded to a frame.
fn second_of(options: &HdOptions) -> u32 {
    let num = u128::from(options.fps_num);
    let den = u128::from(options.fps_den);
    let rounded = num
        .checked_add(den / 2)
        .unwrap_or(num)
        .checked_div(den)
        .unwrap_or(1);
    let value = if rounded == 0 { 1 } else { rounded };
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Encode one output frame.
/// How many converted pictures the decoding thread keeps ready ahead of the encoder.
const PIPELINE_DEPTH: usize = 8;

/// Encodes one converted picture.
fn encode_planes<W: Write>(
    encoder: &mut HdEncoder,
    (planes, packed): (&YuvPlanes, Option<&[u8]>),
    frame_index: u64,
    options: &HdOptions,
    packets: &mut PacketWriter<'_, W>,
) -> Result<(), TranscodeError> {
    let pts = i64::try_from(frame_index)
        .map_err(|_| TranscodeError::Unsupported("frame index too large".to_string()))?;
    let encoded = encoder.encode_packed(planes, packed, pts, options)?;
    for packet in &encoded {
        packets.write_packet(packet, options)?;
    }
    Ok(())
}

/// Flush the encoder and write remaining packets.
fn finish_encoder<W: Write>(
    encoder: &mut HdEncoder,
    options: &HdOptions,
    packets: &mut PacketWriter<'_, W>,
) -> Result<(), TranscodeError> {
    let rest = encoder.flush()?;
    for packet in &rest {
        packets.write_packet(packet, options)?;
    }
    Ok(())
}

/// `frame` as RGB24 at `width` x `height` with square pixels, the picture fitted in with bars: the HD transcode's
/// rendering, for showing a frame at the disc's HD size.
pub(crate) fn render_fit(
    frame: &VideoFrame,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, TranscodeError> {
    render_rgb_frame(
        frame,
        &HdOptions {
            width,
            height,
            fps_num: 1,
            fps_den: 1,
            target_kbps: 0,
            max_kbps: 0,
            codec: HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        },
    )
}

/// [`plane_planes_as`] for a progressive picture.
#[cfg(test)]
fn plane_planes(frame: &VideoFrame, options: &HdOptions) -> Option<YuvPlanes> {
    plane_planes_as(frame, options, (false, Shrink::Sharp))
}

/// The stream's planes made from the decoded picture's own, without turning it into RGB and back: brought to 8-bit
/// 4:2:0 ([`crate::plane_colour::plane_picture`], M12.50), as they are when the picture fills the stream's frame ([`direct_planes`],
/// M12.46) or scaled in the planes ([`scaled_planes`], M12.49), and their colours moved to the stream's at 16–235 (BT.709,
/// M6.1215 an SD stream's BT.601: [`HdOptions::colours`]) ([`crate::plane_colour::ColourMap`], M12.50) where there are
/// fewer pixels: before a picture is made larger, after one is made smaller (M6.1215: an SD stream's luma then takes its
/// part of the chroma from the source's, [`sd_luma_part`]). With `fields` (M6.653, under "Use Maximum Render Quality"
/// only) an interlaced picture whose fields stay apart, each scaled from its own lines
/// ([`crate::resample::scale_plane_fields_filtered`]); made smaller as `shrink` says (M6.767: [`Shrink::Whole`] for a
/// field's moment, whose lines are woven with the other field's). `None`: the picture is rendered through RGB (RGB, odd
/// sizes or places). HDR and BT.2020 colours (4:4:4 too) are the stream's first, by a table (M12.71,
/// [`crate::colour_table::standard_picture`]), but for `fields`.
fn plane_planes_as(
    frame: &VideoFrame,
    options: &HdOptions,
    (fields, shrink): (bool, Shrink),
) -> Option<YuvPlanes> {
    if fields && !options.rendering.max_quality {
        return None;
    }
    let matrix = options.colours().conversion();
    let Some(map) = crate::plane_colour::colour_map_to(frame.color, matrix) else {
        // M12.71: HDR and BT.2020, by a table of the conversion through RGB.
        let standard = (!fields)
            .then(|| crate::colour_table::standard_picture(frame, matrix))
            .flatten()?;
        return plane_planes_as(&standard, options, (fields, shrink));
    };
    // M6.790: 4:2:2 chroma made 4:2:0 within each field, not from two lines of the two fields' moments.
    let (mut picture, map) = crate::plane_colour::mapped_picture(frame, map, fields)?;
    let output = usize::try_from(options.width)
        .ok()?
        .checked_mul(usize::try_from(options.height).ok()?)?;
    let before = map.filter(|_| picture.width.saturating_mul(picture.height) <= output);
    if let Some(map) = before {
        let (mut y, mut u, mut v) = (
            picture.y.into_owned(),
            picture.u.into_owned(),
            picture.v.into_owned(),
        );
        let size = (picture.width, picture.height);
        map.apply((&mut y, &mut u, &mut v), size, fields)?;
        picture = PlanePicture {
            y: Cow::Owned(y),
            u: Cow::Owned(u),
            v: Cow::Owned(v),
            ..picture
        };
    }
    let after = map.filter(|_| before.is_none());
    let mut part = None;
    let mut planes = match direct_planes(picture, frame, options) {
        Ok(planes) => planes,
        Err(picture) => {
            let planes = scaled_planes(
                &picture,
                frame,
                options,
                (after.map_or(16, |map| map.black), fields, shrink),
            )?;
            part = after
                .filter(|map| map.mixes() && matrix == filmcraft_color::Matrix::Bt601)
                .and_then(|map| sd_luma_part(&map, &picture, frame, options, (fields, shrink)));
            planes
        }
    };
    if let Some(map) = after {
        let size = (
            usize::try_from(options.width).ok()?,
            usize::try_from(options.height).ok()?,
        );
        let samples = (
            planes.y.as_mut_slice(),
            planes.u.as_mut_slice(),
            planes.v.as_mut_slice(),
        );
        match &part {
            Some(part) => map.apply_with_part(samples, part, size)?,
            None => map.apply(samples, size, fields)?,
        }
    }
    Some(planes)
}

/// M6.1215: the part of the chroma that each luma sample of an SD stream's picture takes when its matrix changes after it
/// is made smaller ([`plane_planes_as`]; most often an HD picture in BT.709): the source's chroma's, scaled into the
/// picture's place as its luma is ([`crate::dvd_planes::scaled_part`]), as a DVD's (M6.575), which the conversion through
/// RGB has (each pixel's own colour). Taken from the smaller picture's 4:2:0 chroma, colour edges would blur into the
/// luma. (An HD stream's pictures as before: a BT.601 picture larger than its frame is rare.) `None`: taken so.
fn sd_luma_part(
    map: &crate::plane_colour::ColourMap,
    picture: &PlanePicture<'_>,
    frame: &VideoFrame,
    options: &HdOptions,
    (fields, shrink): (bool, Shrink),
) -> Option<Vec<u8>> {
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )?;
    let size = |value: u32| usize::try_from(value).ok();
    let place = (
        size(geometry.x)?,
        size(geometry.y)?,
        size(geometry.width)?,
        size(geometry.height)?,
    );
    crate::dvd_planes::scaled_part(
        map,
        picture,
        (size(options.width)?, size(options.height)?),
        place,
        (options.rendering.max_quality, fields, shrink),
    )
}

/// The decoded picture's own planes (8-bit 4:2:0, [`crate::plane_colour::plane_picture`]) when the picture already fills the stream's
/// frame (M12.46): the output's size, edge to edge (no bars). Nothing is then scaled, nor turned into RGB and back:
/// that round trip took 7 of a 1080p frame's 8 milliseconds before the encoder (the hardware encoder waited on it),
/// and lost a little in each direction (the colour averaged again from the RGB). `Err`: the picture, to be scaled.
fn direct_planes<'a>(
    picture: PlanePicture<'a>,
    frame: &VideoFrame,
    options: &HdOptions,
) -> Result<YuvPlanes, PlanePicture<'a>> {
    let full = Geometry {
        x: 0,
        y: 0,
        width: options.width,
        height: options.height,
    };
    let fills = frame.width == options.width
        && frame.height == options.height
        && target_geometry(
            frame.width,
            frame.height,
            frame.par,
            options.width,
            (options.height, options.wide),
        ) == Some(full);
    if !fills {
        return Err(picture);
    }
    let width = picture.width;
    Ok(YuvPlanes {
        y: picture.y.into_owned(),
        u: picture.u.into_owned(),
        v: picture.v.into_owned(),
        y_stride: width,
        uv_stride: width / 2,
    })
}

/// M12.49: the decoded picture's own planes (8-bit 4:2:0, [`crate::plane_colour::plane_picture`]) of another size than the stream's, or
/// another shape, scaled straight in the planes into the stream's: the luma and each chroma plane on their own, the
/// luma by the same scaler as the RGB path ([`render_rgb`]'s bilinear sampling, or "Use Maximum Render Quality"'s
/// area filter), the chroma by the area filter's taps, with bars around the picture where its shape leaves them
/// (`black` luma, 128 chroma: the picture's black, as its colours are moved after). Nothing is turned into RGB and back, and the scaler goes over one luma and two
/// quarter-size chroma planes instead of three full colours: a 4K picture to 1080p took 13 of its 18 milliseconds
/// that way. `None` (rendered through RGB): an odd size or an odd place in the frame (the chroma would fall between
/// samples). Made smaller as `shrink` says (M6.767).
fn scaled_planes(
    picture: &PlanePicture<'_>,
    frame: &VideoFrame,
    options: &HdOptions,
    (black, fields, shrink): (u8, bool, Shrink),
) -> Option<YuvPlanes> {
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )?;
    let even = |value: u32| value.is_multiple_of(2);
    if ![
        frame.width,
        frame.height,
        options.width,
        options.height,
        geometry.x,
        geometry.y,
        geometry.width,
        geometry.height,
    ]
    .into_iter()
    .all(even)
    {
        return None;
    }
    let size = |value: u32| usize::try_from(value).ok();
    let (sw, sh) = (size(frame.width)?, size(frame.height)?);
    let (ow, oh) = (size(options.width)?, size(options.height)?);
    let place = (
        size(geometry.x)?,
        size(geometry.y)?,
        size(geometry.width)?,
        size(geometry.height)?,
    );
    let half = |(x, y, w, h): (usize, usize, usize, usize)| (x / 2, y / 2, w / 2, h / 2);
    let (y, u, v) = (&*picture.y, &*picture.u, &*picture.v);
    let mut out_y = vec![black; ow.checked_mul(oh)?];
    let mut out_u = vec![128_u8; (ow / 2).checked_mul(oh / 2)?];
    let mut out_v = out_u.clone();
    if fields {
        // M6.653: each field from its own lines (its chroma lines too, which alternate as the luma's do).
        let pixels = Samples::Pixels;
        crate::resample::scale_plane_fields_filtered(y, (sw, sh), &mut out_y, ow, place, pixels)?;
        for (source, out) in [(u, &mut out_u), (v, &mut out_v)] {
            crate::resample::scale_plane_fields_filtered(
                source,
                (sw / 2, sh / 2),
                out,
                ow / 2,
                half(place),
                Samples::Chroma,
            )?;
        }
        return Some(YuvPlanes {
            y: out_y,
            u: out_u,
            v: out_v,
            y_stride: ow,
            uv_stride: ow / 2,
        });
    }
    if options.rendering.max_quality {
        crate::resample::scale_plane_filtered(
            y,
            (sw, sh),
            &mut out_y,
            ow,
            place,
            (Samples::Pixels, crate::resample::Enlarge::Lanczos, shrink),
        )?;
    } else {
        scale_plane_bilinear(y, (sw, sh), &mut out_y, ow, place)?;
    }
    // The chroma, by the area filter's taps (an area average made smaller, a linear interpolation between sample
    // centres made larger) even without "Use Maximum Render Quality". Made smaller (M12.49): through RGB it was
    // averaged, by the 2 x 2 average that made the 4:2:0 planes, and sampled two by two it would alias. Made larger
    // (M12.50): the bilinear sampling's ends met the luma's ends (until M6.951), which at the chroma's spacing puts each chroma
    // sample off its pixels; an SD picture's chroma made HD came out 2 dB further from a filtered reference (720p:
    // 1.4 dB) than with sample centres, and 1.3 dB nearer than through RGB.
    // M6.648: made larger with the luma's Lanczos kernel under "Use Maximum Render Quality".
    let chroma_from = (sw / 2, sh / 2);
    let enlarge = if options.rendering.max_quality {
        crate::resample::Enlarge::Lanczos
    } else {
        crate::resample::Enlarge::Linear
    };
    for (source, out) in [(u, &mut out_u), (v, &mut out_v)] {
        crate::resample::scale_plane_filtered(
            source,
            chroma_from,
            out,
            ow / 2,
            half(place),
            (Samples::Chroma, enlarge, shrink),
        )?;
    }
    Some(YuvPlanes {
        y: out_y,
        u: out_u,
        v: out_v,
        y_stride: ow,
        uv_stride: ow / 2,
    })
}

/// [`render_rgb`]'s bilinear sampling on one plane of 8-bit samples (M12.49): `source` (`sw` x `sh`) into the rectangle
/// `(x, y, width, height)` of `out`, `stride` samples a row, the rest left as it is.
pub(crate) fn scale_plane_bilinear(
    source: &[u8],
    (sw, sh): (usize, usize),
    out: &mut [u8],
    stride: usize,
    place: (usize, usize, usize, usize),
) -> Option<()> {
    scale_plane_bilinear_as(source, (sw, sh), out, stride, place, false)
}

/// [`scale_plane_bilinear`], with `fields` (M6.575) each output line made of the source lines of its own field, at
/// the place the line has in the frame, as [`render_rgb_fields_at`] makes them ([`field_rows`]): an interlaced
/// picture's two moments are not mixed.
pub(crate) fn scale_plane_bilinear_as(
    source: &[u8],
    (sw, sh): (usize, usize),
    out: &mut [u8],
    stride: usize,
    (x, y, width, height): (usize, usize, usize, usize),
    fields: bool,
) -> Option<()> {
    if width == 0 || height == 0 {
        return Some(());
    }
    if sw == 0
        || sh == 0
        || source.len() < sw.checked_mul(sh)?
        || x.checked_add(width)? > stride
        || out.len() < y.checked_add(height)?.checked_mul(stride)?
    {
        return None;
    }
    let axis = |position: usize, content: usize, from: usize| -> Option<(usize, usize, u32)> {
        let at = source_coordinate(
            u32::try_from(position).ok()?,
            0,
            u32::try_from(content).ok()?,
            u32::try_from(from).ok()?,
        );
        let last = from - 1;
        let first = usize::try_from(at >> FIXED_POINT_SHIFT)
            .unwrap_or(last)
            .min(last);
        Some((
            first,
            first.saturating_add(1).min(last),
            u32::try_from(at & (FIXED_POINT_ONE - 1)).unwrap_or(0),
        ))
    };
    let columns: Vec<(usize, usize, u32)> = (0..width)
        .map(|c| axis(c, width, sw))
        .collect::<Option<_>>()?;
    let rows: Vec<(usize, usize, u32)> = if fields {
        (0..height)
            .map(|r| {
                Some(field_rows(
                    u32::try_from(y.checked_add(r)?).ok()?,
                    (u32::try_from(y).ok()?, u32::try_from(height).ok()?),
                    u32::try_from(sh).ok()?,
                    sh,
                ))
            })
            .collect::<Option<_>>()?
    } else {
        (0..height)
            .map(|r| axis(r, height, sh))
            .collect::<Option<_>>()?
    };
    let content = out.get_mut(y * stride..(y + height) * stride)?;
    crate::resample::in_rows(content, stride, |index, row| {
        let (Some(&(r0, r1, fy)), Some(row)) = (rows.get(index), row.get_mut(x..x + width)) else {
            return;
        };
        let (Some(top), Some(bottom)) = (
            source.get(r0 * sw..(r0 + 1) * sw),
            source.get(r1 * sw..(r1 + 1) * sw),
        ) else {
            return;
        };
        for (slot, &(c0, c1, fx)) in row.iter_mut().zip(&columns) {
            let sample = |line: &[u8], at: usize| line.get(at).copied().unwrap_or(0);
            *slot = interpolate_channel(
                sample(top, c0),
                sample(top, c1),
                sample(bottom, c0),
                sample(bottom, c1),
                fx,
                fy,
            );
        }
    });
    Some(())
}

/// `frame` scaled into the stream's frame and converted to BT.709 at 16–235 (M6.1215: an SD stream's BT.601) on the
/// graphics card (M12.52), when [`crate::gpu_yuv::convert_placed`] takes it; `None`: rendered on the CPU.
fn gpu_planes(frame: &VideoFrame, options: &HdOptions) -> Option<YuvPlanes> {
    if !crate::gpu_yuv::gpu_conversion() {
        return None;
    }
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )?;
    let [y, u, v] = crate::gpu_yuv::convert_placed(
        frame,
        (geometry.x, geometry.y, geometry.width, geometry.height),
        (options.width, options.height),
        options.colours().conversion() == filmcraft_color::Matrix::Bt709,
    )?;
    let width = usize::try_from(options.width).ok()?;
    Some(YuvPlanes {
        y,
        u,
        v,
        y_stride: width,
        uv_stride: width / 2,
    })
}

/// Render a source frame into an RGB24 HD frame.
pub(crate) fn render_rgb_frame(
    frame: &VideoFrame,
    options: &HdOptions,
) -> Result<Vec<u8>, TranscodeError> {
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )
    .ok_or_else(|| TranscodeError::Unsupported("invalid frame geometry".to_string()))?;
    let rgba = crate::colour_table::rgba(frame);
    // Encore's "Use Maximum Render Quality": the filtered scaler.
    let rendered = if options.rendering.max_quality {
        crate::resample::render_rgb_filtered(
            &rgba,
            (frame.width, frame.height),
            (geometry.x, geometry.y, geometry.width, geometry.height),
            (options.width, options.height),
        )
    } else {
        render_rgb(
            &rgba,
            frame.width,
            frame.height,
            geometry,
            options.width,
            options.height,
        )
    };
    rendered.ok_or_else(|| TranscodeError::Unsupported("failed to render frame".to_string()))
}

/// [`render_rgb_frame`] for an interlaced source whose fields stay apart ([`fields_from`]): each output line made of
/// the source lines of its own field ([`render_rgb_fields_at`]). "Use Maximum Render Quality" does not change it,
/// as on a DVD.
pub(crate) fn render_rgb_fields_frame(
    frame: &VideoFrame,
    options: &HdOptions,
) -> Result<Vec<u8>, TranscodeError> {
    let geometry = target_geometry(
        frame.width,
        frame.height,
        frame.par,
        options.width,
        (options.height, options.wide),
    )
    .ok_or_else(|| TranscodeError::Unsupported("invalid frame geometry".to_string()))?;
    render_rgb_rows(
        &crate::colour_table::rgba_of_fields(frame),
        (frame.width, frame.height),
        geometry,
        (options.width, options.height),
        true,
    )
    .ok_or_else(|| TranscodeError::Unsupported("failed to render frame".to_string()))
}

/// The shape of an output frame's pixels: HDV's 1440 x 1080 is shown 16:9, its pixels 4:3 wide (M6.393); the other HD
/// sizes have square pixels. A standard-definition frame (M10.41) had been shown 4:3 or, `wide`, 16:9 across its whole
/// width (8:9 and 32:27 for 720 x 480, 16:15 and 64:45 for 720 x 576; [`sd_picture_moved`]): M6.1316, its picture is in
/// the middle of it as a DVD's ([`target_geometry`]).
fn output_pixel_aspect(width: u32, height: u32, wide: bool) -> (u32, u32) {
    match (width, height, wide) {
        (1440, 1080, _) => (4, 3),
        (720, 480, false) => (8, 9),
        (720, 480, true) => (32, 27),
        (720, 576, false) => (16, 15),
        (720, 576, true) => (64, 45),
        _ => (1, 1),
    }
}

/// M6.1313: the shape of an output frame's pixels as its H.264 says it (the VUI's sample aspect ratio): an SD Blu-ray's
/// (M10.41) is one the format allows, ITU-R BT.601's, H.264's `aspect_ratio_idc` 3 and 5 for 720 x 480 (10:11 and
/// 40:33, 4:3 and 16:9) and 2 and 4 for 720 x 576 (12:11 and 16:11), as Encore's SD Blu-ray says (M6.1316: its NTSC
/// 4:3 H.264 says `aspect_ratio_idc` 3); it had said the DVD's frame's whole 720 ([`output_pixel_aspect`]: 8:9, 32:27,
/// 16:15 and 64:45), which a Blu-ray's SD video may not (docs/formats/bdmv.md). M6.1316: the picture is in the middle
/// 704 (702) pixels that these shapes make 4:3 or 16:9 ([`target_geometry`]). The others are [`output_pixel_aspect`]'s.
fn stream_sample_aspect(width: u32, height: u32, wide: bool) -> (u32, u32) {
    match (width, height, wide) {
        (720, 480, false) => (10, 11),
        (720, 480, true) => (40, 33),
        (720, 576, false) => (12, 11),
        (720, 576, true) => (16, 11),
        _ => output_pixel_aspect(width, height, wide),
    }
}

/// Compute letterbox/pillarbox geometry for an HD output frame (of pixels shaped as [`output_pixel_aspect`] says).
/// M6.1316: an SD Blu-ray's frame (720 x 480 or 720 x 576, M10.41) as a DVD's: the picture in its middle 704 pixels
/// (702 on PAL) at the title's 4:3 or 16:9, a picture the frame's own filling it as it is
/// ([`crate::place_on_a_dvd`]), as Encore places a title's video there, H.264 and MPEG-2 (docs/encore-behavior.md 9.65:
/// 640 x 480 in columns 8 to 712, a 720 x 480 4:3 one all 720). It had been fitted into all 720 ([`sd_picture_moved`]),
/// 2 % wider than the 10:11 or 40:33 that the stream says since M6.1313; DiscCraft's MPEG-2 SD Blu-ray placed it so
/// already (as a DVD's). M6.1307: its width stays to the nearest four pixels from an even pixel
/// ([`crate::picture::target_geometry_in_fours`]), where a DVD's is to the nearest two (a 4:3 one on PAL 704 from pixel 8,
/// a DVD's 702 from pixel 9): the planes ([`scaled_planes`]) and the graphics card's area ([`gpu_area`]) start on an even
/// pixel.
fn target_geometry(
    source_width: u32,
    source_height: u32,
    par: (u32, u32),
    output_width: u32,
    (output_height, output_wide): (u32, bool),
) -> Option<Geometry> {
    if source_width == 0 || source_height == 0 || output_width == 0 || output_height == 0 {
        return None;
    }
    if let Some(standard) = sd_standard(output_width, output_height) {
        let placed = crate::picture::target_geometry_in_fours(
            source_width,
            source_height,
            par,
            output_height,
            crate::picture::disc_target(standard, output_wide),
        )?;
        return Some(Geometry {
            x: placed.x,
            y: placed.y,
            width: placed.width,
            height: placed.height,
        });
    }
    whole_frame_geometry(
        source_width,
        source_height,
        par,
        output_width,
        (output_height, output_wide),
    )
}

/// M6.1316: the TV standard of an SD Blu-ray's frame `width` x `height` (720 x 480 or 720 x 576, M10.41), `None` for an
/// HD one.
pub(crate) fn sd_standard(width: u32, height: u32) -> Option<crate::Standard> {
    match (width, height) {
        (720, 480) => Some(crate::Standard::Ntsc),
        (720, 576) => Some(crate::Standard::Pal),
        _ => None,
    }
}

/// M6.1316: whether a picture of `size` pixels of the shape `par` lies elsewhere in the frame of an SD Blu-ray of
/// `standard`, on a title that is 16:9 when `wide`, than before (fitted into all 720 pixels, [`whole_frame_geometry`]):
/// what an encode of it made before is made again.
pub(crate) fn sd_picture_moved(
    (width, height): (u32, u32),
    par: (u32, u32),
    (standard, wide): (crate::Standard, bool),
) -> bool {
    let lines = if standard == crate::Standard::Ntsc {
        480
    } else {
        576
    };
    whole_frame_geometry(width, height, par, 720, (lines, wide))
        != target_geometry(width, height, par, 720, (lines, wide))
}

/// [`target_geometry`] in the whole frame, its pixels shaped as [`output_pixel_aspect`] says: an HD frame's, and an SD
/// one's before M6.1316.
fn whole_frame_geometry(
    source_width: u32,
    source_height: u32,
    par: (u32, u32),
    output_width: u32,
    (output_height, output_wide): (u32, bool),
) -> Option<Geometry> {
    if source_width == 0 || source_height == 0 || output_width == 0 || output_height == 0 {
        return None;
    }
    let (wide, tall) = output_pixel_aspect(output_width, output_height, output_wide);
    // The picture's shape over the frame's, as both are shown.
    let left = u128::from(source_width)
        .checked_mul(u128::from(par.0.max(1)))?
        .checked_mul(u128::from(output_height))?
        .checked_mul(u128::from(tall))?;
    let right = u128::from(source_height)
        .checked_mul(u128::from(par.1.max(1)))?
        .checked_mul(u128::from(output_width))?
        .checked_mul(u128::from(wide))?;
    let placed = crate::picture::fitted(
        (source_width, source_height),
        (output_width, output_height),
        (left, right),
        false,
    )?;
    Some(Geometry {
        x: placed.x,
        y: placed.y,
        width: placed.width,
        height: placed.height,
    })
}

/// [`render_rgb`] for the other transcodes (the DVD's 720 pixel wide frame): the picture at `(x, y)` of the
/// output, `(width, height)` large.
pub(crate) fn render_rgb_at(
    rgba: &[u8],
    source: (u32, u32),
    (x, y, width, height): (u32, u32, u32, u32),
    output: (u32, u32),
) -> Option<Vec<u8>> {
    let geometry = Geometry {
        x,
        y,
        width,
        height,
    };
    render_rgb(rgba, source.0, source.1, geometry, output.0, output.1)
}

/// [`render_rgb_at`] for an interlaced picture (M12.26): each output line is made of the source lines of its own
/// field (the even lines of the top field, the odd ones of the bottom field), at the place the line has in the
/// frame, so the two moments of the picture stay apart when it is scaled.
pub(crate) fn render_rgb_fields_at(
    rgba: &[u8],
    source: (u32, u32),
    (x, y, width, height): (u32, u32, u32, u32),
    output: (u32, u32),
) -> Option<Vec<u8>> {
    let geometry = Geometry {
        x,
        y,
        width,
        height,
    };
    render_rgb_rows(
        rgba,
        (source.0, source.1),
        geometry,
        (output.0, output.1),
        true,
    )
}

/// The two source lines (and the weight of the second, in [`FIXED_POINT_SHIFT`] bits) of output line `position` of an
/// interlaced picture: its place in the frame ([`source_coordinate`]), taken to the lines of its field (the
/// output line's parity), the second line of the field clamped at the field's last.
fn field_rows(
    position: u32,
    (origin, content): (u32, u32),
    source: u32,
    lines: usize,
) -> (usize, usize, u32) {
    let parity = usize::try_from(position % 2).unwrap_or(0);
    let frame = source_coordinate(position, origin, content, source);
    // The field's own coordinate: (frame - parity) / 2 lines.
    let field = frame.saturating_sub(u64::try_from(parity).unwrap_or(0) * FIXED_POINT_ONE) / 2;
    let last_line = lines.saturating_sub(1);
    // The field's last line: the last line of that parity (the other field's when the picture has one line).
    let field_last = if last_line >= parity {
        (last_line - parity) / 2
    } else {
        0
    };
    let line = |index: usize| (index * 2 + parity).min(last_line);
    let first = usize::try_from(field >> FIXED_POINT_SHIFT)
        .unwrap_or(field_last)
        .min(field_last);
    let second = first.saturating_add(1).min(field_last);
    let weight = u32::try_from(field & (FIXED_POINT_ONE - 1)).unwrap_or(0);
    (line(first), line(second), weight)
}

/// Render RGBA source into RGB24 output with bilinear sampling, the picture in `geometry` and black around it.
///
/// The arithmetic is [`sample_bilinear`]'s, pixel for pixel: each source pixel composited onto black once, the
/// columns' and rows' source positions and weights worked out once, and the rows shared out between the CPU's
/// cores (a 1920 x 1080 frame for the HD transcode and the preview's HD titles).
fn render_rgb(
    rgba: &[u8],
    source_width: u32,
    source_height: u32,
    geometry: Geometry,
    output_width: u32,
    output_height: u32,
) -> Option<Vec<u8>> {
    render_rgb_rows(
        rgba,
        (source_width, source_height),
        geometry,
        (output_width, output_height),
        false,
    )
}

/// [`render_rgb`], with `fields` each output line made of its own field's lines ([`render_rgb_fields_at`]).
fn render_rgb_rows(
    rgba: &[u8],
    (source_width, source_height): (u32, u32),
    geometry: Geometry,
    (output_width, output_height): (u32, u32),
    fields: bool,
) -> Option<Vec<u8>> {
    let width = usize::try_from(output_width).ok()?;
    let height = usize::try_from(output_height).ok()?;
    let size = width.checked_mul(height)?.checked_mul(3)?;
    let mut rgb = vec![0u8; size];
    let end_x = geometry.x.checked_add(geometry.width)?;
    let end_y = geometry.y.checked_add(geometry.height)?;
    if geometry.width == 0 || geometry.height == 0 {
        return Some(rgb);
    }
    let sw = usize::try_from(source_width).ok()?;
    let sh = usize::try_from(source_height).ok()?;
    if sw == 0 || sh == 0 || end_x > output_width || end_y > output_height {
        return None;
    }
    let source_pixels = sw.checked_mul(sh)?;
    let (pixels, _) = rgba.as_chunks::<4>();
    let pixels = pixels.get(..source_pixels)?;

    let axis = |position: u32, origin: u32, content: u32, source: u32, last: usize| {
        let at = source_coordinate(position, origin, content, source);
        let first = usize::try_from(at >> FIXED_POINT_SHIFT)
            .unwrap_or(last)
            .min(last);
        let second = first.saturating_add(1).min(last);
        let weight = u32::try_from(at & (FIXED_POINT_ONE - 1)).unwrap_or(0);
        (first, second, weight)
    };
    let columns: Vec<(usize, usize, u32)> = (geometry.x..end_x)
        .map(|x| axis(x, geometry.x, geometry.width, source_width, sw - 1))
        .collect();
    let rows: Vec<(usize, usize, u32)> = (geometry.y..end_y)
        .map(|y| {
            if fields {
                field_rows(y, (geometry.y, geometry.height), source_height, sh)
            } else {
                axis(y, geometry.y, geometry.height, source_height, sh - 1)
            }
        })
        .collect();

    let stride = width.checked_mul(3)?;
    let left = usize::try_from(geometry.x).ok()?.checked_mul(3)?;
    let top = usize::try_from(geometry.y).ok()?;
    let content_rows = rgb.get_mut(top.checked_mul(stride)?..)?;
    let place = Place {
        stride,
        left,
        source_width: sw,
        columns: &columns,
        rows: &rows,
    };
    // A picture without see-through pixels (every video frame) is read as it is: composited onto black, an
    // opaque pixel keeps its colour, so the copy that compositing makes is not needed.
    if pixels.iter().all(|pixel| pixel[3] == 255) {
        fill_rows(content_rows, &place, pixels, |pixel: [u8; 4]| {
            [pixel[0], pixel[1], pixel[2]]
        });
    } else {
        // Composited onto black once.
        let composited: Vec<[u8; 3]> = pixels.iter().map(|pixel| composite_pixel(*pixel)).collect();
        fill_rows(content_rows, &place, &composited, |pixel: [u8; 3]| pixel);
    }
    Some(rgb)
}

/// [`render_rgb`] for a picture placed anywhere (a slideshow's pan and zoom, M6.365): at `(x, y)` of the output,
/// `(width, height)` large, cut where it reaches past the frame. The arithmetic is the same as for a picture inside
/// the frame: each column and row takes its source position from where it lies in the whole picture.
pub(crate) fn render_rgb_placed(
    rgba: &[u8],
    (source_width, source_height): (u32, u32),
    (x, y, width, height): (i64, i64, u32, u32),
    (output_width, output_height): (u32, u32),
) -> Option<Vec<u8>> {
    let out_w = usize::try_from(output_width).ok()?;
    let out_h = usize::try_from(output_height).ok()?;
    let mut rgb = vec![0u8; out_w.checked_mul(out_h)?.checked_mul(3)?];
    // The part of the picture inside the frame.
    let (x0, x1) = (
        x.max(0),
        x.checked_add(i64::from(width))?
            .min(i64::from(output_width)),
    );
    let (y0, y1) = (
        y.max(0),
        y.checked_add(i64::from(height))?
            .min(i64::from(output_height)),
    );
    if width == 0 || height == 0 || x0 >= x1 || y0 >= y1 {
        return Some(rgb);
    }
    let sw = usize::try_from(source_width).ok()?;
    let sh = usize::try_from(source_height).ok()?;
    if sw == 0 || sh == 0 {
        return None;
    }
    let (pixels, _) = rgba.as_chunks::<4>();
    let pixels = pixels.get(..sw.checked_mul(sh)?)?;
    let axis = |offset: i64, content: u32, source: u32, last: usize| {
        let at = source_coordinate(u32::try_from(offset).ok()?, 0, content, source);
        let first = usize::try_from(at >> FIXED_POINT_SHIFT)
            .unwrap_or(last)
            .min(last);
        let second = first.saturating_add(1).min(last);
        let weight = u32::try_from(at & (FIXED_POINT_ONE - 1)).unwrap_or(0);
        Some((first, second, weight))
    };
    let columns = (x0..x1)
        .map(|column| axis(column - x, width, source_width, sw - 1))
        .collect::<Option<Vec<_>>>()?;
    let rows = (y0..y1)
        .map(|row| axis(row - y, height, source_height, sh - 1))
        .collect::<Option<Vec<_>>>()?;
    let stride = out_w.checked_mul(3)?;
    let left = usize::try_from(x0).ok()?.checked_mul(3)?;
    let top = usize::try_from(y0).ok()?;
    let content_rows = rgb.get_mut(top.checked_mul(stride)?..)?;
    let place = Place {
        stride,
        left,
        source_width: sw,
        columns: &columns,
        rows: &rows,
    };
    if pixels.iter().all(|pixel| pixel[3] == 255) {
        fill_rows(content_rows, &place, pixels, |pixel: [u8; 4]| {
            [pixel[0], pixel[1], pixel[2]]
        });
    } else {
        let composited: Vec<[u8; 3]> = pixels.iter().map(|pixel| composite_pixel(*pixel)).collect();
        fill_rows(content_rows, &place, &composited, |pixel: [u8; 3]| pixel);
    }
    Some(rgb)
}

/// Where [`fill_rows`] puts the picture: the output's bytes a row and the picture's first byte in a row, the
/// source's width, and for every column and row of the picture the two source positions it lies between and
/// its weight.
struct Place<'a> {
    stride: usize,
    left: usize,
    source_width: usize,
    columns: &'a [(usize, usize, u32)],
    rows: &'a [(usize, usize, u32)],
}

/// The fewest rows worth a thread of their own: starting one costs about as much as scaling a few dozen rows.
const ROWS_PER_WORKER: usize = 48;

/// Fills the picture's rows of the output (`content`, from the picture's first row on) from `source`, whose
/// pixels `colour` turns into RGB; the rows are shared out between threads.
fn fill_rows<P: Copy + Sync>(
    content: &mut [u8],
    place: &Place<'_>,
    source: &[P],
    colour: impl Fn(P) -> [u8; 3] + Sync,
) {
    let sw = place.source_width;
    let render_row = |row: &mut [u8], (y0, y1, fy): (usize, usize, u32)| {
        let (Some(above), Some(below)) = (
            source.get(y0 * sw..(y0 + 1) * sw),
            source.get(y1 * sw..(y1 + 1) * sw),
        ) else {
            return;
        };
        let Some(out) = row.get_mut(place.left..) else {
            return;
        };
        let (out, _) = out.as_chunks_mut::<3>();
        for (slot, &(x0, x1, fx)) in out.iter_mut().zip(place.columns) {
            let (Some(c00), Some(c01), Some(c10), Some(c11)) =
                (above.get(x0), above.get(x1), below.get(x0), below.get(x1))
            else {
                continue;
            };
            *slot = interpolate_rgb(
                colour(*c00),
                colour(*c01),
                colour(*c10),
                colour(*c11),
                fx,
                fy,
            );
        }
    };
    let rows = place.rows;
    let workers = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .clamp(1, (rows.len() / ROWS_PER_WORKER).max(1));
    let per_worker = rows.len().div_ceil(workers).max(1);
    if workers == 1 {
        for (row, weights) in content.chunks_mut(place.stride.max(1)).zip(rows) {
            render_row(row, *weights);
        }
        return;
    }
    // M6.499: the blocks on the shared pool of worker threads, not threads started for each picture.
    use rayon::prelude::*;
    content
        .par_chunks_mut(per_worker.saturating_mul(place.stride.max(1)))
        .zip(rows.par_chunks(per_worker))
        .for_each(|(mine, block)| {
            for (row, weights) in mine.chunks_mut(place.stride.max(1)).zip(block) {
                render_row(row, *weights);
            }
        });
}

/// Where in `source_size` pixels the middle of pixel `output_pos` of `content_size` (from `origin` on) lies, in
/// [`FIXED_POINT_SHIFT`] bits from the middle of the first one; at the sides no further out than the outermost. M6.951: the
/// outermost pixels were laid on the outermost ones, which at the sides put the picture up to half a new pixel off its
/// place, and off its colour, which is scaled by the middles ([`crate::resample`]).
pub(crate) fn source_coordinate(
    output_pos: u32,
    origin: u32,
    content_size: u32,
    source_size: u32,
) -> u64 {
    if content_size == 0 || source_size == 0 {
        return 0;
    }
    // (2 p + 1) s / 2 c - 1 / 2, over 2 c. (Of 32-bit numbers: it fits.)
    let (content, source) = (u128::from(content_size), u128::from(source_size));
    let middle = (u128::from(output_pos.saturating_sub(origin)) * 2 + 1) * source;
    let at = middle.saturating_sub(content) * u128::from(FIXED_POINT_ONE) / (content * 2);
    let last = u64::from(source_size - 1) * FIXED_POINT_ONE;
    u64::try_from(at).unwrap_or(u64::MAX).min(last)
}

/// Sample RGBA bilinearly and composite alpha onto black (the reference [`render_rgb`] matches).
#[cfg(test)]
pub(crate) fn sample_bilinear(
    rgba: &[u8],
    source_width: u32,
    source_height: u32,
    sx: u64,
    sy: u64,
) -> Option<[u8; 3]> {
    let width = usize::try_from(source_width).ok()?;
    let height = usize::try_from(source_height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }

    let x0 = usize::try_from(sx >> FIXED_POINT_SHIFT)
        .unwrap_or(width.saturating_sub(1))
        .min(width.saturating_sub(1));
    let y0 = usize::try_from(sy >> FIXED_POINT_SHIFT)
        .unwrap_or(height.saturating_sub(1))
        .min(height.saturating_sub(1));
    let x1 = x0.checked_add(1).unwrap_or(x0).min(width.saturating_sub(1));
    let y1 = y0
        .checked_add(1)
        .unwrap_or(y0)
        .min(height.saturating_sub(1));

    let fx = u32::try_from(sx & (FIXED_POINT_ONE - 1)).ok()?;
    let fy = u32::try_from(sy & (FIXED_POINT_ONE - 1)).ok()?;

    let p00 = pixel_at(rgba, width, x0, y0)?;
    let p01 = pixel_at(rgba, width, x1, y0)?;
    let p10 = pixel_at(rgba, width, x0, y1)?;
    let p11 = pixel_at(rgba, width, x1, y1)?;

    let c00 = composite_pixel(p00);
    let c01 = composite_pixel(p01);
    let c10 = composite_pixel(p10);
    let c11 = composite_pixel(p11);
    Some(interpolate_rgb(c00, c01, c10, c11, fx, fy))
}

/// Read one RGBA pixel.
#[cfg(test)]
fn pixel_at(rgba: &[u8], width: usize, x: usize, y: usize) -> Option<[u8; 4]> {
    let index = y.checked_mul(width)?.checked_add(x)?.checked_mul(4)?;
    let end = index.checked_add(4)?;
    let slice = rgba.get(index..end)?;
    if slice.len() != 4 {
        return None;
    }
    let mut pixel = [0u8; 4];
    pixel.copy_from_slice(slice);
    Some(pixel)
}

/// Composite an RGBA pixel onto black.
fn composite_pixel(pixel: [u8; 4]) -> [u8; 3] {
    let [r, g, b, a] = pixel;
    [
        composite_channel(r, a),
        composite_channel(g, a),
        composite_channel(b, a),
    ]
}

/// Composite one channel onto black.
fn composite_channel(color: u8, alpha: u8) -> u8 {
    let value = (u32::from(color) * u32::from(alpha) + 127) / 255;
    u8::try_from(value).unwrap_or(255)
}

/// Bilinearly interpolate RGB channels.
fn interpolate_rgb(
    c00: [u8; 3],
    c01: [u8; 3],
    c10: [u8; 3],
    c11: [u8; 3],
    fx: u32,
    fy: u32,
) -> [u8; 3] {
    let [r00, g00, b00] = c00;
    let [r01, g01, b01] = c01;
    let [r10, g10, b10] = c10;
    let [r11, g11, b11] = c11;

    [
        interpolate_channel(r00, r01, r10, r11, fx, fy),
        interpolate_channel(g00, g01, g10, g11, fx, fy),
        interpolate_channel(b00, b01, b10, b11, fx, fy),
    ]
}

/// Bilinearly interpolate one channel, to the nearest level. M6.951: cut to a whole level across and again down, it came
/// out 1 to 1.5 levels too dark.
fn interpolate_channel(c00: u8, c01: u8, c10: u8, c11: u8, fx: u32, fy: u32) -> u8 {
    // Across with 8 bits past the level, down with 24 (under 2^32).
    let across = |left: u8, right: u8| {
        (u32::from(left) * (FIXED_POINT_ONE_U32 - fx) + u32::from(right) * fx + 128) >> 8
    };
    let (top, bottom) = (across(c00, c01), across(c10, c11));
    let value = (top * (FIXED_POINT_ONE_U32 - fy) + bottom * fy + (1 << 23)) >> 24;
    u8::try_from(value).unwrap_or(255)
}

/// Write one RGB pixel into the output buffer.
#[cfg(test)]
fn write_rgb(rgb: &mut [u8], output_width: u32, y: u32, x: u32, pixel: [u8; 3]) -> Option<()> {
    let width = usize::try_from(output_width).ok()?;
    let row = usize::try_from(y).ok()?.checked_mul(width)?;
    let col = usize::try_from(x).ok()?;
    let index = row.checked_add(col)?.checked_mul(3)?;
    let end = index.checked_add(3)?;
    let slot = rgb.get_mut(index..end)?;
    if slot.len() != 3 {
        return None;
    }
    slot.copy_from_slice(&pixel);
    Some(())
}

/// Convert RGB24 to YUV 4:2:0 at limited range, BT.709 (M6.1215: an SD stream's BT.601, [`HdOptions::colours`]).
fn rgb_to_yuv(rgb: &[u8], options: &HdOptions) -> Result<YuvPlanes, TranscodeError> {
    rgb_to_yuv_as(rgb, options, false)
}

/// [`rgb_to_yuv`]; `fields`: each chroma line from the two lines of its own field around it (4:2:0 of an interlaced
/// frame: the chroma lines alternate between the fields, 13818-2 6.1.1.8 / H.264 6.2), so the colours of two
/// moments do not mix.
fn rgb_to_yuv_as(
    rgb: &[u8],
    options: &HdOptions,
    fields: bool,
) -> Result<YuvPlanes, TranscodeError> {
    let width = usize::try_from(options.width)
        .map_err(|_| TranscodeError::Unsupported("output width too large".to_string()))?;
    let height = usize::try_from(options.height)
        .map_err(|_| TranscodeError::Unsupported("output height too large".to_string()))?;
    let chroma_width = width / 2;
    let chroma_height = height / 2;
    let y_size = width
        .checked_mul(height)
        .ok_or_else(|| TranscodeError::Unsupported("luma plane too large".to_string()))?;
    let uv_size = chroma_width
        .checked_mul(chroma_height)
        .ok_or_else(|| TranscodeError::Unsupported("chroma plane too large".to_string()))?;

    let mut y = vec![0u8; y_size];
    let mut u = vec![0u8; uv_size];
    let mut v = vec![0u8; uv_size];

    let weights = Weights::of(options.colours().conversion());
    fill_luma(&mut y, rgb, (width, height), weights)
        .ok_or_else(|| TranscodeError::Unsupported("failed to build luma plane".to_string()))?;
    fill_chroma(&mut u, &mut v, rgb, (width, height), (fields, weights))
        .ok_or_else(|| TranscodeError::Unsupported("failed to build chroma planes".to_string()))?;

    Ok(YuvPlanes {
        y,
        u,
        v,
        y_stride: width,
        uv_stride: chroma_width,
    })
}

/// Rows of a picture each thread of the colour conversion takes at least (M12.41): the conversion runs on the thread
/// that feeds the encoder, so a hardware encoder waits on it unless it uses the other cores too.
const CONVERT_ROWS_PER_WORKER: usize = 64;

/// How many threads convert a picture of `rows` rows.
fn convert_workers(rows: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .clamp(1, (rows / CONVERT_ROWS_PER_WORKER).max(1))
}

/// Fill the luma plane (by `weights`, [`luma_u8`]), the rows shared out among threads.
fn fill_luma(
    y: &mut [u8],
    rgb: &[u8],
    (width, height): (usize, usize),
    weights: Weights,
) -> Option<()> {
    fill_luma_on(y, rgb, (width, height), (convert_workers(height), weights))
}

/// [`fill_luma`] on `workers` threads. Each luma value depends on its own pixel only, so the plane is the same
/// however the rows are shared out.
fn fill_luma_on(
    y: &mut [u8],
    rgb: &[u8],
    (width, height): (usize, usize),
    (workers, weights): (usize, Weights),
) -> Option<()> {
    let row_bytes = width.checked_mul(3)?;
    let rgb = rgb.get(..row_bytes.checked_mul(height)?)?;
    let y = y.get_mut(..width.checked_mul(height)?)?;
    if width == 0 || height == 0 {
        return Some(());
    }
    let convert = |out: &mut [u8], input: &[u8]| {
        for (out_row, in_row) in out
            .chunks_exact_mut(width)
            .zip(input.chunks_exact(row_bytes))
        {
            for (value, &[r, g, b]) in out_row.iter_mut().zip(in_row.as_chunks::<3>().0) {
                *value = luma_u8([r, g, b], weights);
            }
        }
    };
    let per_worker = height.div_ceil(workers.max(1)).max(1);
    if per_worker >= height {
        convert(y, rgb);
        return Some(());
    }
    // M6.499: the blocks on the shared pool of worker threads, not threads started for each picture.
    use rayon::prelude::*;
    y.par_chunks_mut(per_worker.saturating_mul(width))
        .zip(rgb.par_chunks(per_worker.saturating_mul(row_bytes)))
        .for_each(|(out, input)| convert(out, input));
    Some(())
}

/// Fill the chroma planes from the colours around each sample. Down, it lies between two lines next to each other, or
/// (`fields`) two lines of one field (chroma line `cy` of field `cy % 2`: its lines `4 (cy / 2) + cy % 2` and two
/// below), three quarters of the nearer one (M6.795: the top field's first, the bottom field's second). Across, it lies
/// on every second pixel (M6.795; H.264's type 0): half of that one and a quarter of each beside it. The chroma rows are
/// shared out among threads.
fn fill_chroma(
    u: &mut [u8],
    v: &mut [u8],
    rgb: &[u8],
    (width, height): (usize, usize),
    (fields, weights): (bool, Weights),
) -> Option<()> {
    fill_chroma_on(
        (u, v),
        rgb,
        (width, height),
        (fields, weights),
        convert_workers(height / 2),
    )
}

/// [`fill_chroma`] on `workers` threads (each chroma value depends on the pixels of its own two lines only).
fn fill_chroma_on(
    (u, v): (&mut [u8], &mut [u8]),
    rgb: &[u8],
    (width, height): (usize, usize),
    (fields, weights): (bool, Weights),
    workers: usize,
) -> Option<()> {
    let chroma_width = width / 2;
    let chroma_height = height / 2;
    let row_bytes = width.checked_mul(3)?;
    let rgb = rgb.get(..row_bytes.checked_mul(height)?)?;
    let size = chroma_width.checked_mul(chroma_height)?;
    let (u, v) = (u.get_mut(..size)?, v.get_mut(..size)?);
    if chroma_width == 0 || chroma_height == 0 {
        return Some(());
    }
    // The two picture lines chroma line `cy` is made from.
    let lines = |cy: usize| -> Option<(&[u8], &[u8])> {
        let (y0, y1) = if fields {
            let first = (cy / 2).checked_mul(4)?.checked_add(cy % 2)?;
            let second = first.checked_add(2)?;
            (first, if second < height { second } else { first })
        } else {
            let first = cy.checked_mul(2)?;
            (first, first.checked_add(1)?)
        };
        let line = |y: usize| {
            rgb.get(y.checked_mul(row_bytes)?..y.checked_add(1)?.checked_mul(row_bytes)?)
        };
        Some((line(y0)?, line(y1)?))
    };
    // Chroma rows from `first_row` on, into `u` / `v` (whole rows).
    let convert = |first_row: usize, u: &mut [u8], v: &mut [u8]| -> Option<()> {
        for (index, (u_row, v_row)) in u
            .chunks_exact_mut(chroma_width)
            .zip(v.chunks_exact_mut(chroma_width))
            .enumerate()
        {
            let row = first_row.checked_add(index)?;
            let (top, bottom) = lines(row)?;
            let parts = line_parts(row, fields);
            // A pixel's colour between the two lines, in quarters.
            let between = |top: [u8; 3], bottom: [u8; 3]| -> [u16; 3] {
                let [r0, g0, b0] = top.map(u16::from);
                let [r1, g1, b1] = bottom.map(u16::from);
                let (a, b) = parts;
                [a * r0 + b * r1, a * g0 + b * g1, a * b0 + b * b1]
            };
            let pairs = top.as_chunks::<6>().0.iter().zip(bottom.as_chunks::<6>().0);
            let mut before = None;
            for (
                (cb_out, cr_out),
                (&[r00, g00, b00, r01, g01, b01], &[r10, g10, b10, r11, g11, b11]),
            ) in u_row.iter_mut().zip(v_row.iter_mut()).zip(pairs)
            {
                let own = between([r00, g00, b00], [r10, g10, b10]);
                let after = between([r01, g01, b01], [r11, g11, b11]);
                let [r, g, b] = around(before.unwrap_or(own), own, after);
                let (cb, cr) = chroma_u8([r, g, b], weights);
                *cb_out = cb;
                *cr_out = cr;
                before = Some(after);
            }
        }
        Some(())
    };
    let per_worker = chroma_height.div_ceil(workers.max(1)).max(1);
    if per_worker >= chroma_height {
        return convert(0, u, v);
    }
    let block = per_worker.saturating_mul(chroma_width);
    // M6.499: the blocks on the shared pool of worker threads, not threads started for each picture.
    use rayon::prelude::*;
    u.par_chunks_mut(block)
        .zip(v.par_chunks_mut(block))
        .enumerate()
        .map(|(index, (u, v))| convert(index.saturating_mul(per_worker), u, v))
        .collect::<Option<Vec<()>>>()
        .map(|_| ())
}

/// What chroma line `row` of a 4:2:0 picture takes of each of the two lines it lies between, in quarters ([`fill_chroma`]).
fn line_parts(row: usize, fields: bool) -> (u16, u16) {
    match (fields, row % 2) {
        (false, _) => (2, 2),
        (true, 0) => (3, 1),
        (true, _) => (1, 3),
    }
}

/// The colour of a chroma sample on the pixel `own` from it and the pixels `before` and `after` it (each in quarters).
fn around(before: [u16; 3], own: [u16; 3], after: [u16; 3]) -> [f64; 3] {
    let [r0, g0, b0] = before;
    let [r1, g1, b1] = own;
    let [r2, g2, b2] = after;
    [r0 + 2 * r1 + r2, g0 + 2 * g1 + g2, b0 + 2 * b1 + b2].map(|sum| f64::from(sum) / 16.0)
}

/// The luma plane as it was filled before M12.41, one pixel at a time (the reference the faster one is checked
/// against).
#[cfg(test)]
fn fill_luma_reference(
    y: &mut [u8],
    rgb: &[u8],
    (width, height): (usize, usize),
    weights: Weights,
) -> Option<()> {
    for row in 0..height {
        for col in 0..width {
            let pixel = get_rgb(rgb, width, col, row)?;
            let value = luma_u8(pixel, weights);
            let index = row.checked_mul(width)?.checked_add(col)?;
            *y.get_mut(index)? = value;
        }
    }
    Some(())
}

/// The chroma planes filled one pixel at a time, as they were before M12.41 (the reference; [`fill_chroma`] says which
/// pixels each sample takes).
#[cfg(test)]
fn fill_chroma_reference(
    u: &mut [u8],
    v: &mut [u8],
    rgb: &[u8],
    (width, height): (usize, usize),
    (fields, weights): (bool, Weights),
) -> Option<()> {
    let chroma_width = width / 2;
    let chroma_height = height / 2;
    for cy in 0..chroma_height {
        let (y0, y1) = if fields {
            let first = (cy / 2).checked_mul(4)?.checked_add(cy % 2)?;
            let second = first.checked_add(2)?;
            (first, if second < height { second } else { first })
        } else {
            let first = cy.checked_mul(2)?;
            (first, first.checked_add(1)?)
        };
        for cx in 0..chroma_width {
            let x0 = cx.checked_mul(2)?;
            let parts = line_parts(cy, fields);
            let mut sums = [0.0_f64; 3];
            for (x, across) in [(x0.saturating_sub(1), 1), (x0, 2), (x0.checked_add(1)?, 1)] {
                for (y, down) in [(y0, parts.0), (y1, parts.1)] {
                    for (sum, value) in sums.iter_mut().zip(get_rgb(rgb, width, x, y)?) {
                        *sum += f64::from(value) * f64::from(across) * f64::from(down) / 16.0;
                    }
                }
            }
            let (cb, cr) = chroma_u8(sums, weights);
            let index = cy.checked_mul(chroma_width)?.checked_add(cx)?;
            *u.get_mut(index)? = cb;
            *v.get_mut(index)? = cr;
        }
    }
    Some(())
}

/// Read one RGB pixel.
#[cfg(test)]
fn get_rgb(rgb: &[u8], width: usize, x: usize, y: usize) -> Option<[u8; 3]> {
    let index = y.checked_mul(width)?.checked_add(x)?.checked_mul(3)?;
    let end = index.checked_add(3)?;
    let slice = rgb.get(index..end)?;
    if slice.len() != 3 {
        return None;
    }
    let mut pixel = [0u8; 3];
    pixel.copy_from_slice(slice);
    Some(pixel)
}

/// A matrix's weights of red, green and blue in the luma, and what divides blue less the luma and red less the luma
/// (each `2 (1 - weight)`) in the chromas.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Weights {
    r: f64,
    g: f64,
    b: f64,
    cb: f64,
    cr: f64,
}

/// BT.709's (as the conversion had them before M6.1215).
const BT709: Weights = Weights {
    r: 0.2126,
    g: 0.7152,
    b: 0.0722,
    cb: 1.8556,
    cr: 1.5748,
};

/// M6.1215: BT.601's, an SD stream's.
const BT601: Weights = Weights {
    r: 0.299,
    g: 0.587,
    b: 0.114,
    cb: 1.772,
    cr: 1.402,
};

impl Weights {
    fn of(matrix: filmcraft_color::Matrix) -> Self {
        match matrix {
            filmcraft_color::Matrix::Bt601 => BT601,
            filmcraft_color::Matrix::Bt709 | filmcraft_color::Matrix::Bt2020Ncl => BT709,
        }
    }
}

/// Compute limited-range luma by `weights`.
fn luma_u8(pixel: [u8; 3], weights: Weights) -> u8 {
    let [r, g, b] = pixel;
    let luma = weights.r * f64::from(r) + weights.g * f64::from(g) + weights.b * f64::from(b);
    let value = 16.0 + 219.0 * luma / 255.0;
    round_clamp_u8(value)
}

/// Compute limited-range chroma by `weights` from averaged RGB (0 to 255, not rounded).
fn chroma_u8([rf, gf, bf]: [f64; 3], weights: Weights) -> (u8, u8) {
    let yprime = weights.r * rf + weights.g * gf + weights.b * bf;
    let cb = 128.0 + 224.0 * (bf - yprime) / (weights.cb * 255.0);
    let cr = 128.0 + 224.0 * (rf - yprime) / (weights.cr * 255.0);
    (round_clamp_u8(cb), round_clamp_u8(cr))
}

/// Round a floating-point value and clamp it to u8.
fn round_clamp_u8(value: f64) -> u8 {
    let rounded = value.round();
    if rounded <= 0.0 {
        return 0;
    }
    if rounded >= 255.0 {
        return 255;
    }
    // In range 1..=254 after the checks above, so the conversion is exact.
    rounded as u8
}

/// Write an access-unit index file, as [`read_h264_index`] reads it: an encoded stream's, or one demuxed as it is.
pub fn write_h264_index(path: &Path, units: &[AccessUnit]) -> Result<(), TranscodeError> {
    let file = File::create(path).map_err(|error| io_error(path, error))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(MAGIC)
        .map_err(|error| io_error(path, error))?;
    let count = u32::try_from(units.len())
        .map_err(|_| TranscodeError::Unsupported("too many access units".to_string()))?;
    writer
        .write_all(&count.to_le_bytes())
        .map_err(|error| io_error(path, error))?;
    for unit in units {
        write_index_entry(&mut writer, unit).map_err(|error| io_error(path, error))?;
    }
    writer.flush().map_err(|error| io_error(path, error))?;
    Ok(())
}

/// Write one index entry.
fn write_index_entry<W: Write>(writer: &mut W, unit: &AccessUnit) -> std::io::Result<()> {
    writer.write_all(&unit.offset.to_le_bytes())?;
    writer.write_all(&unit.len.to_le_bytes())?;
    writer.write_all(&unit.pts.to_le_bytes())?;
    writer.write_all(&unit.dts.to_le_bytes())?;
    writer.write_all(&[u8::from(unit.keyframe)])?;
    Ok(())
}

/// Parse one index entry.
fn parse_entry(entry: &[u8]) -> Result<AccessUnit, TranscodeError> {
    let offset = read_u64_at(entry, 0)?;
    let len = read_u32_at(entry, 8)?;
    let pts = read_i64_at(entry, 12)?;
    let dts = read_i64_at(entry, 20)?;
    let key = entry
        .get(28)
        .copied()
        .ok_or_else(|| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    Ok(AccessUnit {
        offset,
        len,
        pts,
        dts,
        keyframe: key != 0,
    })
}

/// Read a little-endian u64 at a byte offset.
fn read_u64_at(bytes: &[u8], start: usize) -> Result<u64, TranscodeError> {
    let end = start
        .checked_add(8)
        .ok_or_else(|| TranscodeError::Unsupported("index offset overflow".to_string()))?;
    let slice = bytes
        .get(start..end)
        .ok_or_else(|| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    let array = <[u8; 8]>::try_from(slice)
        .map_err(|_| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    Ok(u64::from_le_bytes(array))
}

/// Read a little-endian u32 at a byte offset.
fn read_u32_at(bytes: &[u8], start: usize) -> Result<u32, TranscodeError> {
    let end = start
        .checked_add(4)
        .ok_or_else(|| TranscodeError::Unsupported("index offset overflow".to_string()))?;
    let slice = bytes
        .get(start..end)
        .ok_or_else(|| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    let array = <[u8; 4]>::try_from(slice)
        .map_err(|_| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

/// Read a little-endian i64 at a byte offset.
fn read_i64_at(bytes: &[u8], start: usize) -> Result<i64, TranscodeError> {
    let end = start
        .checked_add(8)
        .ok_or_else(|| TranscodeError::Unsupported("index offset overflow".to_string()))?;
    let slice = bytes
        .get(start..end)
        .ok_or_else(|| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    let array = <[u8; 8]>::try_from(slice)
        .map_err(|_| TranscodeError::Unsupported("index entry is truncated".to_string()))?;
    Ok(i64::from_le_bytes(array))
}

/// Report progress every ten frames.
fn report_progress(progress: &mut dyn FnMut(f32), index: u64, frames: u64) {
    let done = index.checked_add(1).unwrap_or(frames);
    if done == 0 || !done.is_multiple_of(PROGRESS_INTERVAL) {
        return;
    }
    progress(progress_fraction(done, frames));
}

/// Compute a clamped progress fraction.
fn progress_fraction(done: u64, frames: u64) -> f32 {
    if frames == 0 {
        return 1.0;
    }
    let done_f = f64::from(u32::try_from(done).unwrap_or(u32::MAX));
    let frames_f = f64::from(u32::try_from(frames).unwrap_or(u32::MAX));
    let fraction = if frames_f == 0.0 {
        1.0
    } else {
        done_f / frames_f
    };
    fraction.clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::{
        AccessUnit, HdOptions, VideoFrame, YuvPlanes, chroma_u8, direct_planes, fill_chroma_on,
        fill_chroma_reference, fill_luma_on, fill_luma_reference, frame_count, moment_planes,
        plane_planes, read_h264_index, render_rgb_frame, rgb_to_yuv, rgb_to_yuv_as, scaled_planes,
        second_pass_mean, target_geometry, write_h264_index,
    };
    use super::{BT601, BT709, GpuScale, gpu_fields, gpu_scale, half_frame};
    use super::{HardwareCodec, HardwareMaker, LONG_FROM, NVIDIA_FROM, first_mean_on};
    use super::{
        HdStep, TranscodeError, config_at_mean, held_at, later_passes, nvidia_short,
        over_in_the_middle, over_pass_mean,
    };
    use crate::plane_colour::plane_picture;
    use std::path::Path;

    /// [`direct_planes`] of `frame`'s own planes (`None`: not taken, or not filling the stream's frame).
    fn direct(frame: &VideoFrame, options: &HdOptions) -> Option<YuvPlanes> {
        direct_planes(plane_picture(frame)?, frame, options).ok()
    }

    /// [`scaled_planes`] of `frame`'s own planes, the bars black at 16.
    fn scaled(frame: &VideoFrame, options: &HdOptions) -> Option<YuvPlanes> {
        scaled_planes(
            &plane_picture(frame)?,
            frame,
            options,
            (16, false, super::Shrink::Sharp),
        )
    }

    /// A decoded 8-bit Y'CbCr picture of `width` x `height` with chroma `chroma`, its samples counting up.
    fn yuv_frame(
        (width, height): (u32, u32),
        chroma: filmcraft_frame::Chroma,
        color: filmcraft_color::ColorInfo,
        par: (u32, u32),
    ) -> filmcraft_frame::VideoFrame {
        let (w, h) = (width as usize, height as usize);
        let (cw, ch) = match chroma {
            filmcraft_frame::Chroma::C420 => (w / 2, h / 2),
            filmcraft_frame::Chroma::C422 => (w / 2, h),
            filmcraft_frame::Chroma::C444 => (w, h),
        };
        let plane = |len: usize, seed: usize| {
            std::sync::Arc::new(
                (0..len)
                    .map(|i| ((i * 7 + seed) % 220 + 16) as u8)
                    .collect(),
            )
        };
        filmcraft_frame::VideoFrame {
            width,
            height,
            data: filmcraft_frame::PixelData::Yuv8 {
                planes: [plane(w * h, 0), plane(cw * ch, 3), plane(cw * ch, 5)],
                chroma,
                alpha: None,
            },
            color,
            par,
            pts: filmcraft_time::Tick(0),
        }
    }

    fn options_of(width: u32, height: u32) -> HdOptions {
        HdOptions {
            width,
            height,
            fps_num: 24000,
            fps_den: 1001,
            target_kbps: 15_000,
            max_kbps: 40_000,
            codec: super::HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        }
    }

    /// M12.47: the hardware's second pass corrects its average by how far the first pass's size came from the target,
    /// only when it was over (M6.1425: by more than 1 %, a hundredth further down) or under by 2 % to 30 %, within half
    /// and one and a half times, under nine tenths of the peak.
    #[test]
    fn the_second_hardware_pass_corrects_the_average_by_the_first_size() {
        let (mean, max) = (13_500_000, 40_000_000);
        // Within 1 % over and 2 % under: the first pass is kept.
        assert_eq!(second_pass_mean(mean, max, 1000, 1000), None);
        assert_eq!(second_pass_mean(mean, max, 1000, 1010), None);
        assert_eq!(second_pass_mean(mean, max, 1000, 985), None);
        // Over: less (10 % over -> 1000 / 1100 of the average, and a hundredth less; 1.5 % over too).
        assert_eq!(second_pass_mean(mean, max, 1000, 1100), Some(12_149_999));
        assert_eq!(second_pass_mean(mean, max, 1000, 1015), Some(13_167_487));
        // Under by 2 % to 30 %: more.
        assert_eq!(second_pass_mean(mean, max, 1000, 900), Some(15_000_000));
        // Further under: an easy video, kept.
        assert_eq!(second_pass_mean(mean, max, 1000, 600), None);
        // Far over: at most halved.
        assert_eq!(second_pass_mean(mean, max, 1000, 5000), Some(6_750_000));
        // Never over nine tenths of the peak.
        assert_eq!(
            second_pass_mean(30_000_000, max, 1000, 800),
            Some(36_000_000)
        );
        // Nothing written or no target: nothing to correct.
        assert_eq!(second_pass_mean(mean, max, 1000, 0), None);
        assert_eq!(second_pass_mean(mean, max, 0, 1000), None);
        // M6.1425: a pass made again for being over goes only lower.
        assert_eq!(over_pass_mean(mean, 1000, 1010), None);
        assert_eq!(over_pass_mean(mean, 1000, 900), None);
        assert_eq!(over_pass_mean(mean, 1000, 1100), Some(12_149_999));
        assert_eq!(over_pass_mean(mean, 0, 1100), None);
    }

    /// M6.1458: a hardware stream over a target at its peak (Encore's Maximum Quality H.264: 35 Mbit/s at a peak of
    /// 35; an asset's rate without a peak of its own) is made again at the corrected average, a hundredth less, not at
    /// nine tenths of the peak, which only a raised average keeps under.
    #[test]
    fn a_target_at_its_peak_is_made_again_just_lower() {
        let peak = 35_000_000;
        // 3.9 % over: 1000 / 1039 of the average, a hundredth less (it was 31.5 Mbit/s).
        assert_eq!(over_pass_mean(peak, 1000, 1039), Some(33_349_374));
        assert_eq!(second_pass_mean(peak, peak, 1000, 1039), Some(33_349_374));
        // 1.5 % over at 12 Mbit/s with a peak of 12 (it was 10.8).
        assert_eq!(
            second_pass_mean(12_000_000, 12_000_000, 1000, 1015),
            Some(11_704_433)
        );
        // Raised: still under nine tenths of the peak, and never lower than the first (it went to 31.5 Mbit/s).
        assert_eq!(
            second_pass_mean(30_000_000, peak, 1000, 800),
            Some(31_500_000)
        );
        assert_eq!(second_pass_mean(peak, peak, 1000, 900), None);
        assert_eq!(second_pass_mean(31_500_000, peak, 1000, 900), None);
    }

    /// M6.1458: on the graphics card, a target at its peak made again lower takes its peak down with it (NVIDIA's
    /// encoder codes an average under its peak as a variable rate, 10 % under on detailed pictures); one under its
    /// peak, a raised one and the first pass keep the peak. M6.1761: a constant rate made again lower takes its peak
    /// down too (it kept its target, and so came out as large as before).
    #[test]
    fn a_target_at_its_peak_made_again_lower_lowers_its_peak_on_the_card() {
        let at_peak = HdOptions {
            target_kbps: 35_000,
            max_kbps: 35_000,
            ..options_of(1920, 1080)
        };
        let rates = |options: &HdOptions, mean: Option<u32>| {
            let config = super::gpu_config(options, mean, None);
            (config.bitrate, config.max_bitrate)
        };
        assert_eq!(rates(&at_peak, None), (35_000_000, 35_000_000));
        assert_eq!(rates(&at_peak, Some(33_349_374)), (33_349_374, 33_349_374));
        let under_peak = options_of(1920, 1080);
        assert_eq!(
            rates(&under_peak, Some(14_000_000)),
            (14_000_000, 40_000_000)
        );
        assert_eq!(
            rates(&under_peak, Some(16_000_000)),
            (16_000_000, 40_000_000)
        );
        // A constant rate keeps the target in its first pass, and is lowered as a whole made again.
        let constant = HdOptions {
            mode: crate::RateMode::Cbr,
            ..at_peak.clone()
        };
        assert_eq!(rates(&constant, None), (35_000_000, 35_000_000));
        assert_eq!(rates(&constant, Some(33_349_374)), (33_349_374, 33_349_374));
    }

    /// The sizes a fake hardware encoder's passes come out at: a step of the average its stream answers to (NVIDIA's
    /// answers in steps of 3 % to 4 %, M6.1425), as in `steps` (from an average, kbit/s, on; the highest first).
    struct Steps {
        steps: Vec<(u32, u64)>,
        asked: Vec<u32>,
    }

    impl Steps {
        fn pass(&mut self, mean: u32, (es, index): (&Path, &Path)) -> Option<u64> {
            self.asked.push(mean);
            let size = self
                .steps
                .iter()
                .find(|(from, _)| mean >= from * 1000)
                .map(|(_, size)| *size)?;
            fs::write(es, size.to_le_bytes()).ok()?;
            fs::write(index, mean.to_le_bytes()).ok()?;
            Some(size)
        }
    }

    /// M6.1665: a stream is over in the middle when its groups of pictures but for those in its first and last second took
    /// more than a hundredth over their share of the target (pictures too busy for the rate), not when only its first or
    /// last pictures did (a short clip's first pictures, the last ones of a clip encoded as a picture more than its source
    /// has), and not when no group is left between.
    #[test]
    fn a_stream_is_over_in_the_middle_only_between_its_first_and_last_groups() {
        // 720p 59.94 at 3.5 Mbit/s: 7,299.7 bytes a picture.
        let options = HdOptions {
            width: 1280,
            height: 720,
            fps_num: 60_000,
            fps_den: 1001,
            target_kbps: 3_500,
            max_kbps: 40_000,
            codec: super::HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: super::HdPreset::default(),
        };
        // Groups of 60 pictures, the given bytes each.
        let stream = |groups: &[u32]| -> Vec<AccessUnit> {
            groups
                .iter()
                .flat_map(|&bytes| (0..60).map(move |at| (at == 0, bytes)))
                .scan(0_u64, |offset, (keyframe, len)| {
                    let unit = AccessUnit {
                        offset: *offset,
                        len,
                        pts: 0,
                        dts: 0,
                        keyframe,
                    };
                    *offset += u64::from(len);
                    Some(unit)
                })
                .collect()
        };
        // 1 % over the share is 7,372.7 bytes a picture.
        assert!(over_in_the_middle(
            &stream(&[7_300, 7_400, 7_300]),
            &options
        ));
        assert!(!over_in_the_middle(
            &stream(&[7_300, 7_370, 7_300]),
            &options
        ));
        assert!(!over_in_the_middle(
            &stream(&[30_000, 7_200, 7_200, 20_000]),
            &options
        ));
        assert!(over_in_the_middle(
            &stream(&[30_000, 7_200, 7_600, 20_000]),
            &options
        ));
        assert!(!over_in_the_middle(&stream(&[30_000, 30_000]), &options));
        assert!(!over_in_the_middle(&stream(&[30_000]), &options));
        assert!(!over_in_the_middle(&[], &options));
    }

    /// M6.1671: the passes made again after a hardware encoder's first each tell how far they are, in a share of the work
    /// after it and as making the stream again (a two-pass's second as encoding it): it goes on, never back, and is whole
    /// only at the end. The first of them told all of it and the second nothing. M6.1689: each tells where it begins too
    /// (before the stream there is replaced).
    #[test]
    fn the_passes_made_again_each_tell_their_share() {
        let dir = disccraft_test_support::TempDir::new("hd-pass-shares").unwrap();
        let (es, index) = (dir.join("out.h264"), dir.join("out.idx"));
        let out = (es.as_path(), index.as_path());
        let run = |steps: &[(u32, u64)], two_pass: bool, written: u64| {
            fs::write(&es, written.to_le_bytes()).unwrap();
            fs::write(&index, b"first").unwrap();
            let mut fake = Steps {
                steps: steps.to_vec(),
                asked: Vec::new(),
            };
            let mut pass = |mean: u32, out: (&Path, &Path), progress: &mut dyn FnMut(f32)| {
                progress(0.5);
                progress(1.0);
                Ok::<_, TranscodeError>(fake.pass(mean, out))
            };
            let mut told = Vec::new();
            later_passes(
                &mut pass,
                (6_000_000, 24_000_000, two_pass, 0),
                (1000, written),
                out,
                &mut |fraction, step| told.push((fraction, step)),
            )
            .unwrap();
            told
        };
        let near = |told: &[(f32, HdStep)], wanted: &[(f32, HdStep)]| {
            told.len() == wanted.len()
                && told
                    .iter()
                    .zip(wanted)
                    .all(|((a, s), (b, t))| (a - b).abs() < 1e-6 && s == t)
        };
        // Over twice: two passes made again, a half each. (M6.1689: each told where it begins too.)
        let told = run(&[(5600, 1100), (5200, 1050), (4800, 1030)], false, 1100);
        let wanted = [
            (0.0, HdStep::Again),
            (0.25, HdStep::Again),
            (0.5, HdStep::Again),
            (0.5, HdStep::Again),
            (0.75, HdStep::Again),
            (1.0, HdStep::Again),
        ];
        assert!(near(&told, &wanted), "{told:?}");
        // Within after one: that half alone, the rest is the end's.
        let told = run(&[(5600, 1100), (0, 990)], false, 1100);
        assert!(near(&told, &wanted[..3]), "{told:?}");
        // A two-pass, 10 % under: its second in nine tenths, then one pass for being over in the first half of the tenth
        // left (of two).
        let told = run(&[(6400, 1050), (0, 995)], true, 900);
        let wanted = [
            (0.0, HdStep::Encoding),
            (0.45, HdStep::Encoding),
            (0.9, HdStep::Encoding),
            (0.9, HdStep::Again),
            (0.925, HdStep::Again),
            (0.95, HdStep::Again),
        ];
        assert!(near(&told, &wanted), "{told:?}");
    }

    /// M6.1425: a one-pass H.264 on the hardware that came out over its target by more than a hundredth is made again
    /// at an average corrected for it and a hundredth less, each pass taking the stream's place only when it is smaller,
    /// at most twice; one within a hundredth is kept. A two-pass one's second pass comes first and takes the first's
    /// place (M12.47), then is made again when over.
    #[test]
    fn a_hardware_stream_over_its_target_is_made_again_lower() {
        let dir = disccraft_test_support::TempDir::new("hd-over-passes").unwrap();
        let (es, index) = (dir.join("out.h264"), dir.join("out.idx"));
        let out = (es.as_path(), index.as_path());
        let run = |steps: &[(u32, u64)], (mean, two_pass): (u32, bool), written: u64| {
            fs::write(&es, written.to_le_bytes()).unwrap();
            fs::write(&index, b"first").unwrap();
            let mut fake = Steps {
                steps: steps.to_vec(),
                asked: Vec::new(),
            };
            let mut pass = |mean: u32, out: (&Path, &Path), _: &mut dyn FnMut(f32)| {
                Ok::<_, TranscodeError>(fake.pass(mean, out))
            };
            later_passes(
                &mut pass,
                (mean, 24_000_000, two_pass, 0),
                (1000, written),
                out,
                &mut |_, _| {},
            )
            .unwrap();
            // (Nothing beside them: the passes made again are written under part names.)
            let mut names: Vec<String> = fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            assert_eq!(names, ["out.h264", "out.idx"]);
            let kept = u64::from_le_bytes(fs::read(&es).unwrap().try_into().unwrap());
            (kept, fake.asked)
        };
        // 16 % over: once more at 1000 / 1160 of 6 Mbit/s, a hundredth less, which comes out 1 % under.
        let steps = [(5600, 1160), (4000, 990)];
        assert_eq!(
            run(&steps, (6_000_000, false), 1160),
            (990, vec![5_120_689])
        );
        // 1.85 % over, a pass at just the correction would give the same stream (98 % of the average does): the
        // hundredth less goes a step down.
        let (kept, asked) = run(&[(5870, 1018), (0, 983)], (6_000_000, false), 1018);
        assert_eq!((kept, asked.len()), (983, 1));
        assert!(asked[0] < 5_870_000, "{asked:?}");
        // Still over after one: once more, then no more.
        let steps = [(5600, 1100), (5200, 1050), (4800, 1030), (0, 1020)];
        assert_eq!(run(&steps, (6_000_000, false), 1100).0, 1030);
        // A pass that comes out no smaller is not kept, and none follows it.
        let (kept, asked) = run(&[(0, 1100)], (6_000_000, false), 1100);
        assert_eq!((kept, asked.len()), (1100, 1));
        // Within a hundredth, or under: kept, no pass.
        assert_eq!(run(&[(0, 900)], (6_000_000, false), 1010), (1010, vec![]));
        assert_eq!(run(&[(0, 900)], (6_000_000, false), 700), (700, vec![]));
        // Two passes 10 % over: the second is one of the two passes for being over.
        let steps = [(5600, 1100), (5200, 1050), (4800, 1030), (0, 1020)];
        let (kept, asked) = run(&steps, (6_000_000, true), 1100);
        assert_eq!((kept, asked.len()), (1030, 2));
        // Two passes: 10 % under, a second at more takes the first's place, and comes out 5 % over: made again.
        let steps = [(6400, 1050), (0, 995)];
        let (kept, asked) = run(&steps, (6_000_000, true), 900);
        assert_eq!(kept, 995);
        assert_eq!(asked.len(), 2);
        assert!(asked[0] > 6_000_000 && asked[1] < asked[0], "{asked:?}");
    }

    /// M6.1471: a short H.264 on NVIDIA's encoder that asked for 97 % and came out more than 6.7 % over is made again
    /// at the nine tenths its first pass asked for before, not under them, and lower only when that is over too; one
    /// pass or two. Without a floor (the graphics card's, another maker's, a long one), as before.
    #[test]
    fn a_short_stream_made_again_is_asked_for_nine_tenths_at_the_least() {
        let dir = disccraft_test_support::TempDir::new("hd-over-floor").unwrap();
        let (es, index) = (dir.join("out.h264"), dir.join("out.idx"));
        let out = (es.as_path(), index.as_path());
        let run = |steps: &[(u32, u64)], (two_pass, floor): (bool, u32), written: u64| {
            fs::write(&es, written.to_le_bytes()).unwrap();
            fs::write(&index, b"first").unwrap();
            let mut fake = Steps {
                steps: steps.to_vec(),
                asked: Vec::new(),
            };
            let mut pass = |mean: u32, out: (&Path, &Path), _: &mut dyn FnMut(f32)| {
                Ok::<_, TranscodeError>(fake.pass(mean, out))
            };
            later_passes(
                &mut pass,
                (5_820_000, 24_000_000, two_pass, floor),
                (1000, written),
                out,
                &mut |_, _| {},
            )
            .unwrap();
            let kept = u64::from_le_bytes(fs::read(&es).unwrap().try_into().unwrap());
            (kept, fake.asked)
        };
        // 6.9 % over at 97 % of 6 Mbit/s: the correction (a hundredth less) is under 5.4 Mbit/s, so 5.4, within.
        let steps = [(5400, 1007), (0, 987)];
        assert_eq!(
            run(&steps, (false, 5_400_000), 1069),
            (1007, vec![5_400_000])
        );
        let (kept, asked) = run(&steps, (false, 0), 1069);
        assert_eq!((kept, asked.len()), (987, 1));
        assert!(asked[0] < 5_400_000, "{asked:?}");
        // Nine tenths still over: lower from there.
        let steps = [(5400, 1030), (0, 999)];
        let (kept, asked) = run(&steps, (false, 5_400_000), 1069);
        assert_eq!(kept, 999);
        assert_eq!(asked[0], 5_400_000);
        assert!(asked[1] < 5_400_000, "{asked:?}");
        // A two-pass's second, lower for coming out over, too.
        let (kept, asked) = run(&[(5400, 1007), (0, 987)], (true, 5_400_000), 1069);
        assert_eq!((kept, asked), (1007, vec![5_400_000]));
        // Over by less: the correction is above the nine tenths, as without a floor.
        let steps = [(5500, 1020), (0, 990)];
        assert_eq!(
            run(&steps, (false, 5_400_000), 1030),
            run(&steps, (false, 0), 1030)
        );
        // The rule itself: held only from above the floor to under it.
        assert_eq!(held_at(5_300_000, 5_820_000, 5_400_000), 5_400_000);
        assert_eq!(held_at(5_500_000, 5_820_000, 5_400_000), 5_500_000);
        assert_eq!(held_at(5_200_000, 5_400_000, 5_400_000), 5_200_000);
        assert_eq!(held_at(5_200_000, 5_820_000, 0), 5_200_000);
    }

    /// M6.1471: a short H.264 on NVIDIA's encoder whose target is at its peak takes its peak down with the average
    /// asked, as on the graphics card (M6.1458); not a target under its peak or a raised average, nor without
    /// `lower_peak` (another maker's, a long one). M6.1761: a constant rate's peak is its average, `lower_peak` or not
    /// (made again lower for coming out over its target).
    #[test]
    fn a_short_target_at_its_peak_takes_its_peak_down_on_nvidias_encoder() {
        let at_peak = HdOptions {
            target_kbps: 35_000,
            max_kbps: 35_000,
            ..test_options(1920, 1080)
        };
        let config = |options: &HdOptions, mean: u32, lower_peak: bool| {
            let config = config_at_mean(
                super::hardware_config(options, HardwareCodec::H264, None),
                mean,
                lower_peak,
            );
            (config.bitrate, config.max_bitrate)
        };
        assert_eq!(config(&at_peak, 33_950_000, true), (33_950_000, 33_950_000));
        assert_eq!(
            config(&at_peak, 33_950_000, false),
            (33_950_000, 35_000_000)
        );
        assert_eq!(config(&at_peak, 35_000_000, true), (35_000_000, 35_000_000));
        let under_peak = HdOptions {
            target_kbps: 15_000,
            max_kbps: 40_000,
            ..at_peak.clone()
        };
        assert_eq!(
            config(&under_peak, 14_550_000, true),
            (14_550_000, 40_000_000)
        );
        let constant = HdOptions {
            mode: crate::RateMode::Cbr,
            ..at_peak.clone()
        };
        for lower_peak in [true, false] {
            assert_eq!(
                config(&constant, 33_950_000, lower_peak),
                (33_950_000, 33_950_000)
            );
            assert_eq!(
                config(&constant, 35_000_000, lower_peak),
                (35_000_000, 35_000_000)
            );
        }
    }

    /// The average the first pass of `frames` of `options`' H.264 asks another maker's hardware encoder for.
    fn first_on_other(options: &super::HdOptions, frames: u64) -> u32 {
        first_mean_on(options, HardwareCodec::H264, frames, HardwareMaker::Other)
    }

    /// M6.1429: the first pass of the processor's pictures on a hardware encoder asks for 90 % of the target in a short
    /// H.264 (M12.39), 97 % in one [`LONG_FROM`] long or longer (made again lower when it comes out over, M6.1425), in
    /// one pass or two; HEVC, made once, 90 % at any length; a constant rate, the target. (M6.1471: on another maker's
    /// encoder than NVIDIA's.)
    #[test]
    fn a_long_hardware_h264_asks_for_more_of_its_target() {
        let options = super::HdOptions {
            fps_num: 24_000,
            fps_den: 1001,
            target_kbps: 6000,
            max_kbps: 24_000,
            ..test_options(1920, 1080)
        };
        // The pictures of `seconds` at 23.976 frames a second, the last one starting before its end.
        let frames = |seconds: f64| (seconds * 24_000.0 / 1001.0).ceil() as u64;
        let long = frames(LONG_FROM);
        let h264 = first_on_other;
        assert_eq!(super::HardwareMaker::default(), HardwareMaker::Other);
        for options in [
            options.clone(),
            super::HdOptions {
                mode: crate::RateMode::Vbr2Pass,
                ..options.clone()
            },
        ] {
            assert_eq!(h264(&options, frames(12.0)), 5_400_000);
            assert_eq!(h264(&options, long - 1), 5_400_000);
            assert_eq!(h264(&options, long), 5_820_000);
            assert_eq!(h264(&options, frames(180.0)), 5_820_000);
        }
        assert_eq!(
            first_mean_on(
                &options,
                HardwareCodec::HevcMain10,
                frames(180.0),
                HardwareMaker::Other
            ),
            5_400_000
        );
        let cbr = super::HdOptions {
            mode: crate::RateMode::Cbr,
            ..options.clone()
        };
        assert_eq!(h264(&cbr, frames(12.0)), 6_000_000);
        // Hostile numbers: no frame rate, no frames, every frame.
        let no_rate = super::HdOptions {
            fps_num: 0,
            ..options.clone()
        };
        assert_eq!(h264(&no_rate, 0), 5_400_000);
        assert_eq!(h264(&options, u64::MAX), 5_820_000);
    }

    /// M6.1471: on NVIDIA's encoder, an H.264 asks for 97 % of its target from [`NVIDIA_FROM`] (5 seconds), not from
    /// [`LONG_FROM`], in one pass or two, and 90 % when shorter; an interlaced format's, whose fields go to NVIDIA's
    /// own interface, whoever made the encoder of frames. HEVC keeps 90 %, a constant rate the target.
    #[test]
    fn a_hardware_h264_on_nvidias_encoder_asks_for_more_of_its_target_from_5_seconds() {
        let options = super::HdOptions {
            fps_num: 24_000,
            fps_den: 1001,
            target_kbps: 6000,
            max_kbps: 24_000,
            ..test_options(1920, 1080)
        };
        let frames = |seconds: f64| (seconds * 24_000.0 / 1001.0).ceil() as u64;
        let from = frames(NVIDIA_FROM);
        let on = |options: &super::HdOptions, codec, frames: u64| {
            first_mean_on(options, codec, frames, HardwareMaker::Nvidia)
        };
        let h264 =
            |options: &super::HdOptions, frames: u64| on(options, HardwareCodec::H264, frames);
        for options in [
            options.clone(),
            super::HdOptions {
                mode: crate::RateMode::Vbr2Pass,
                ..options.clone()
            },
        ] {
            assert_eq!(h264(&options, frames(2.0)), 5_400_000);
            assert_eq!(h264(&options, from - 1), 5_400_000);
            assert_eq!(h264(&options, from), 5_820_000);
            assert_eq!(h264(&options, frames(12.0)), 5_820_000);
            assert_eq!(h264(&options, frames(180.0)), 5_820_000);
            // Another maker's: from 36 seconds, as before.
            assert_eq!(first_on_other(&options, frames(12.0)), 5_400_000);
        }
        assert_eq!(
            on(&options, HardwareCodec::HevcMain10, frames(12.0)),
            5_400_000
        );
        let cbr = super::HdOptions {
            mode: crate::RateMode::Cbr,
            ..options.clone()
        };
        assert_eq!(h264(&cbr, frames(12.0)), 6_000_000);
        // 1080i: frames, its fields counted in them; on NVIDIA's own interface either way.
        let fields = super::HdOptions {
            fps_num: 30_000,
            interlaced: true,
            ..options.clone()
        };
        let field_frames = |seconds: f64| (seconds * 30_000.0 / 1001.0).ceil() as u64;
        for maker in [HardwareMaker::Nvidia, HardwareMaker::Other] {
            let ask = |frames| first_mean_on(&fields, HardwareCodec::H264, frames, maker);
            assert_eq!(ask(field_frames(NVIDIA_FROM) - 1), 5_400_000);
            assert_eq!(ask(field_frames(NVIDIA_FROM)), 5_820_000);
            assert_eq!(ask(field_frames(LONG_FROM)), 5_820_000);
            let short = |frames| nvidia_short(&fields, HardwareCodec::H264, frames, maker);
            assert!(short(field_frames(12.0)) && !short(field_frames(LONG_FROM)));
        }
        // Short on NVIDIA's encoder (its peak down at a target at it, nine tenths at the least made again lower): from
        // 5 seconds to under 36, an H.264 at a variable rate.
        let short = |options: &super::HdOptions, codec, frames, maker| {
            nvidia_short(options, codec, frames, maker)
        };
        let nvidia = HardwareMaker::Nvidia;
        assert!(short(&options, HardwareCodec::H264, from, nvidia));
        assert!(short(
            &options,
            HardwareCodec::H264,
            frames(LONG_FROM) - 1,
            nvidia
        ));
        assert!(!short(&options, HardwareCodec::H264, from - 1, nvidia));
        assert!(!short(
            &options,
            HardwareCodec::H264,
            frames(LONG_FROM),
            nvidia
        ));
        assert!(!short(
            &options,
            HardwareCodec::H264,
            frames(12.0),
            HardwareMaker::Other
        ));
        assert!(!short(
            &options,
            HardwareCodec::HevcMain10,
            frames(12.0),
            nvidia
        ));
        assert!(!short(&cbr, HardwareCodec::H264, frames(12.0), nvidia));
        // Hostile numbers: no frame rate, no frames, every frame.
        let no_rate = super::HdOptions {
            fps_num: 0,
            ..options.clone()
        };
        assert_eq!(h264(&no_rate, 0), 5_400_000);
        assert_eq!(h264(&options, u64::MAX), 5_820_000);
    }

    /// M12.69: an interlaced source goes on the card as the processor's path makes it: fields that stay apart at their
    /// own lines as decoded (M12.60), at other lines woven from their moments, fields that do not stay apart one moment
    /// a picture (both upright and in BT.709 only); a progressive source as it is.
    #[test]
    fn interlaced_sources_go_on_the_card_as_moments_of_their_fields() {
        let (top, bottom) = (Some(true), Some(false));
        // Progressive: as it is, turned or converted too.
        for upright in [true, false] {
            assert_eq!(
                gpu_fields((false, None), (false, upright, true)),
                Some((false, None))
            );
        }
        // Fields kept apart at their own lines (1080i into 1080i): woven as decoded; turned: not on the card.
        assert_eq!(
            gpu_fields((true, top), (true, true, false)),
            Some((true, None))
        );
        assert_eq!(
            gpu_fields((true, top), (true, true, true)),
            Some((true, None))
        );
        assert_eq!(gpu_fields((true, top), (true, false, false)), None);
        // At other lines (1080i onto a 480i or 576i disc): woven from their moments, in the source's order.
        assert_eq!(
            gpu_fields((true, bottom), (false, true, false)),
            Some((true, bottom))
        );
        assert_eq!(gpu_fields((true, top), (false, true, true)), None);
        assert_eq!(gpu_fields((true, top), (false, false, false)), None);
        // Not kept apart (a progressive disc, another rate): one moment a picture.
        assert_eq!(
            gpu_fields((false, top), (true, true, false)),
            Some((false, top))
        );
        assert_eq!(
            gpu_fields((false, bottom), (false, true, false)),
            Some((false, bottom))
        );
        assert_eq!(gpu_fields((false, top), (true, true, true)), None);
        assert_eq!(gpu_fields((false, top), (true, false, false)), None);
        // Half a frame: 29.97 and 25 frames a second; none for a rate of no frames.
        let rate = |num, den| filmcraft_time::FrameRate { num, den };
        assert_eq!(half_frame(rate(30_000, 1001)), Some(166_833));
        assert_eq!(half_frame(rate(25, 1)), Some(200_000));
        assert_eq!(half_frame(rate(0, 1)), None);
        assert_eq!(half_frame(rate(25, 0)), None);
        assert_eq!(half_frame(rate(-25, 1)), None);
    }

    /// M12.70: a picture of another size than its place is scaled on the card by the processor's path's filters (a
    /// progressive one by its sharper one, fields by theirs); one of its place's size is left as it is, one of an odd
    /// size to the decoder; the moments of fields woven into a frame are always scaled, or go another way.
    #[test]
    fn the_cards_pictures_are_scaled_by_the_processors_filters() {
        let (hd, small, odd) = ((1920, 1080), (1280, 720), (1919, 1080));
        let progressive = (false, false);
        for (shown, placed) in [(hd, small), ((3840, 2160), small), (small, hd)] {
            let given = gpu_scale(shown, placed, progressive).unwrap();
            assert_eq!(given, GpuScale::new(shown, placed, false));
            assert!(given.is_some());
        }
        assert_eq!(gpu_scale(hd, hd, progressive), Some(None));
        assert_eq!(gpu_scale(odd, small, progressive), Some(None));
        // Fields that stay apart at their own lines (1440 x 1080 to 1920 x 1080).
        let wider = gpu_scale((1440, 1080), hd, (true, false)).unwrap();
        assert_eq!(wider, GpuScale::new((1440, 1080), hd, true));
        // Their moments: one a picture, or woven.
        assert_eq!(gpu_scale(hd, hd, (false, true)), Some(None));
        assert!(gpu_scale(hd, hd, (true, true)).unwrap().is_some());
        assert_eq!(gpu_scale(odd, small, (false, true)), None);
    }

    /// M12.69: the taps the card's scaler gets for 1080i made 720p and 576i are the processor's, the same number for
    /// every sample, each within the source; at the picture's own size each sample is itself.
    #[test]
    fn the_cards_taps_are_the_processors() {
        use crate::resample::{Samples, Shrink};
        for (shown, area, fields) in [
            ((1920, 1080), (1280, 720), false),
            ((1440, 1080), (720, 576), true),
            ((720, 480), (1440, 1080), false),
            ((1920, 1080), (1920, 1080), false),
        ] {
            let scale = GpuScale::new(shown, area, fields).unwrap();
            let shrink = if fields { Shrink::Whole } else { Shrink::Sharp };
            let [across, down] = &scale.luma;
            let [chroma_across, chroma_down] = &scale.chroma;
            let pixels = Samples::Pixels;
            for (table, source, out, samples) in [
                (across, shown.0, area.0, pixels),
                (down, shown.1, area.1, pixels),
                (chroma_across, shown.0 / 2, area.0 / 2, Samples::Chroma),
                (chroma_down, shown.1 / 2, area.1 / 2, pixels),
            ] {
                let (source, out) = (source as usize, out as usize);
                let count = table.count as usize;
                let taps = crate::resample::line_taps(
                    (source, out),
                    samples,
                    crate::resample::Enlarge::Lanczos,
                    shrink,
                );
                assert_eq!(table.first.len(), out);
                assert_eq!(table.weights.len(), out * count);
                if source == out {
                    assert_eq!(count, 1);
                }
                for (index, taps) in taps.iter().enumerate() {
                    let first = table.first[index] as usize;
                    assert!(first + count <= source);
                    // Weight by weight of the source's samples, the same.
                    for sample in 0..source {
                        let given = sample
                            .checked_sub(first)
                            .filter(|at| *at < count)
                            .map_or(0, |at| table.weights[index * count + at]);
                        let wanted = sample
                            .checked_sub(taps.first)
                            .and_then(|at| taps.weights.get(at).copied())
                            .unwrap_or(0);
                        assert_eq!(given, wanted, "{source} -> {out}: {index}, {sample}");
                    }
                }
            }
        }
        for (shown, area) in [((0, 1080), (1280, 720)), ((1919, 1080), (1280, 720))] {
            assert!(GpuScale::new(shown, area, false).is_none(), "{shown:?}");
        }
    }

    /// M12.49: a decoded BT.709 picture of another size is scaled in its planes: a flat colour stays that colour, a
    /// 4:3 picture in a 16:9 frame gets black bars (16, 128, 128) at the sides, and the luma comes out within 2 of the
    /// RGB path's; an odd place in the frame goes through RGB. M12.50: so does a BT.601 picture, its colours moved.
    #[test]
    fn a_picture_of_another_size_is_scaled_in_its_planes() {
        use filmcraft_color::{ColorInfo, Matrix};
        use filmcraft_frame::{Chroma, PixelData, VideoFrame};
        let hd = ColorInfo::default();
        let flat = |(width, height): (u32, u32), [y, u, v]: [u8; 3]| {
            let (w, h) = (width as usize, height as usize);
            VideoFrame {
                width,
                height,
                data: PixelData::Yuv8 {
                    planes: [
                        std::sync::Arc::new(vec![y; w * h]),
                        std::sync::Arc::new(vec![u; w * h / 4]),
                        std::sync::Arc::new(vec![v; w * h / 4]),
                    ],
                    chroma: Chroma::C420,
                    alpha: None,
                },
                color: hd,
                par: (1, 1),
                pts: filmcraft_time::Tick(0),
            }
        };
        // Half each way (as 3840x2160 to 1920x1080) and twice (as larger): a flat colour stays flat.
        for (from, into) in [((64, 36), (32, 18)), ((32, 18), (64, 36))] {
            for max_quality in [false, true] {
                let options = HdOptions {
                    rendering: crate::Rendering {
                        max_quality,
                        frame_blend: false,
                    },
                    ..options_of(into.0, into.1)
                };
                let planes = scaled(&flat(from, [100, 90, 150]), &options)
                    .unwrap_or_else(|| panic!("{from:?} -> {into:?} not scaled in its planes"));
                assert!(planes.y.iter().all(|value| *value == 100), "{from:?}");
                assert!(planes.u.iter().all(|value| *value == 90));
                assert!(planes.v.iter().all(|value| *value == 150));
            }
        }
        // A 4:3 picture in a 16:9 frame: black bars at the sides, the picture between them.
        let planes = scaled(&flat((64, 48), [100, 90, 150]), &options_of(64, 36)).unwrap();
        let row: Vec<u8> = planes.y[..64].to_vec();
        assert_eq!(row[0], 16);
        assert_eq!(row[63], 16);
        assert_eq!(row[32], 100);
        assert_eq!(planes.u[0], 128);
        assert_eq!(planes.u[16], 90);
        // A gradient: the luma within 2 of what the RGB path makes.
        let (w, h) = (64_usize, 36_usize);
        let gradient = VideoFrame {
            data: PixelData::Yuv8 {
                planes: [
                    std::sync::Arc::new((0..w * h).map(|i| (16 + (i % w) * 3) as u8).collect()),
                    std::sync::Arc::new(vec![128; w * h / 4]),
                    std::sync::Arc::new(vec![128; w * h / 4]),
                ],
                chroma: Chroma::C420,
                alpha: None,
            },
            ..flat((64, 36), [0, 0, 0])
        };
        let options = options_of(96, 54);
        let planes = scaled(&gradient, &options).unwrap();
        let rgb = render_rgb_frame(&gradient, &options).unwrap();
        let through_rgb = rgb_to_yuv_as(&rgb, &options, false).unwrap();
        let worst = planes
            .y
            .iter()
            .zip(&through_rgb.y)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= 2, "{worst}");
        // BT.601: in the planes too (M12.50); an odd size: through RGB (an odd place in the frame too, until M6.953 made
        // every place even).
        let sd = VideoFrame {
            color: ColorInfo {
                matrix: Matrix::Bt601,
                ..hd
            },
            ..flat((64, 36), [100, 90, 150])
        };
        assert!(plane_planes(&sd, &options_of(32, 18)).is_some());
        assert!(plane_planes(&flat((62, 48), [100, 90, 150]), &options_of(64, 36)).is_some());
        assert!(scaled(&flat((63, 48), [100, 90, 150]), &options_of(64, 36)).is_none());
        assert!(plane_planes(&flat((63, 48), [100, 90, 150]), &options_of(64, 36)).is_none());
    }

    /// M6.662: a still interlaced SD picture made a 1080i stream's picture through its fields' moments is the picture
    /// scaled whole ([`plane_planes`]); one that keeps its height is left to the field-wise scaling.
    #[test]
    fn a_still_interlaced_picture_is_enlarged_whole() {
        use filmcraft_color::{ColorInfo, Matrix, Range};
        use filmcraft_frame::Chroma;
        let sd = ColorInfo {
            matrix: Matrix::Bt601,
            range: Range::Limited,
            ..ColorInfo::default()
        };
        let frame = yuv_frame((720, 480), Chroma::C420, sd, (8, 9));
        let options = HdOptions {
            wide: false,
            interlaced: true,
            ..options_of(1920, 1080)
        };
        for top_first in [true, false] {
            let out = moment_planes(&frame, [Some(&frame), Some(&frame)], top_first, &options)
                .expect("the planes take it");
            let whole = plane_planes(&frame, &options).expect("the planes take it");
            assert!(
                out.y == whole.y && out.u == whole.u && out.v == whole.v,
                "top first {top_first}"
            );
        }
        let hd = yuv_frame((1920, 1080), Chroma::C420, ColorInfo::default(), (1, 1));
        assert!(moment_planes(&hd, [Some(&hd), Some(&hd)], true, &options).is_none());
    }

    /// M6.790: an interlaced 4:2:2 picture whose fields stay apart at its own height: each 4:2:0 chroma line has the
    /// colour of its own field, made from the two fields' moments (the colours moved to BT.709 too, the luma taking a
    /// part of them) or, without them, within each field.
    #[test]
    fn an_interlaced_four_two_two_pictures_colours_are_its_fields() {
        use filmcraft_color::{ColorInfo, Matrix, Range};
        use filmcraft_frame::{Chroma, PixelData};
        let sd = ColorInfo {
            matrix: Matrix::Bt601,
            range: Range::Limited,
            ..ColorInfo::default()
        };
        let mut options = HdOptions {
            interlaced: true,
            ..options_of(720, 480)
        };
        options.rendering.max_quality = true;
        let lines = |width: usize, values: [u8; 2]| {
            std::sync::Arc::new((0..width * 480).map(|i| values[i / width % 2]).collect())
        };
        let frame = |color: ColorInfo| VideoFrame {
            data: PixelData::Yuv8 {
                planes: [
                    lines(720, [100, 100]),
                    lines(360, [90, 200]),
                    lines(360, [180, 100]),
                ],
                chroma: Chroma::C422,
                alpha: None,
            },
            ..yuv_frame((720, 480), Chroma::C422, color, (8, 9))
        };
        let moments = [ColorInfo::default(), sd].map(|color| {
            moment_planes(&frame(color), [None, None], true, &options).expect("the planes take it")
        });
        let fields = super::plane_planes_as(
            &frame(ColorInfo::default()),
            &options,
            (true, super::Shrink::Whole),
        )
        .expect("the planes take it");
        for (index, out) in moments.iter().chain([&fields]).enumerate() {
            for (plane, width) in [(&out.y, 720), (&out.u, 360), (&out.v, 360)] {
                let [top, bottom] = [0, 1].map(|first| -> Vec<u8> {
                    let lines = plane.chunks(width).skip(first).step_by(2);
                    lines.flatten().copied().collect()
                });
                assert!(
                    top.iter().all(|s| *s == top[0]) && bottom.iter().all(|s| *s == bottom[0]),
                    "{index}: {:?} {:?}",
                    &top[..2],
                    &bottom[..2]
                );
                assert!(width == 720 || top[0].abs_diff(bottom[0]) > 70, "{index}");
            }
        }
    }

    /// M12.46: a decoded picture that already is the stream's size and colours goes to the encoder as it was decoded
    /// (every sample the same, packed rows); anything that needs scaling or bars is scaled (M12.49), other colours and
    /// 4:2:2 are converted in the planes (M12.50), 4:4:4 too (M12.73), and RGB or planes that do not fit the size are rendered.
    #[test]
    fn a_picture_already_in_the_streams_form_goes_through_untouched() {
        use filmcraft_color::{ColorInfo, Matrix, Range};
        use filmcraft_frame::{Chroma, PixelData};
        let hd = ColorInfo::default();
        assert_eq!((hd.matrix, hd.range), (Matrix::Bt709, Range::Limited));
        let frame = yuv_frame((1920, 1080), Chroma::C420, hd, (1, 1));
        let planes = plane_planes(&frame, &options_of(1920, 1080)).unwrap();
        let PixelData::Yuv8 {
            planes: [y, u, v], ..
        } = &frame.data
        else {
            panic!("a Y'CbCr frame")
        };
        assert_eq!((&planes.y, &planes.u, &planes.v), (&**y, &**u, &**v));
        assert_eq!((planes.y_stride, planes.uv_stride), (1920, 960));
        // A 1280x720 stream too.
        let small = yuv_frame((1280, 720), Chroma::C420, hd, (1, 1));
        assert!(direct(&small, &options_of(1280, 720)).is_some());

        // Another size, or bars (an anamorphic picture's shape): scaled, not as it is.
        assert!(direct(&small, &options_of(1920, 1080)).is_none());
        let anamorphic = yuv_frame((1920, 1080), Chroma::C420, hd, (4, 3));
        assert!(direct(&anamorphic, &options_of(1920, 1080)).is_none());
        // BT.601 and full range: their colours moved; 4:2:2: its chroma lines averaged.
        for color in [
            ColorInfo {
                matrix: Matrix::Bt601,
                ..hd
            },
            ColorInfo {
                range: Range::Full,
                ..hd
            },
        ] {
            let other = yuv_frame((1920, 1080), Chroma::C420, color, (1, 1));
            let planes = plane_planes(&other, &options_of(1920, 1080)).unwrap();
            assert_ne!((&planes.y, &planes.u), (&**y, &**u), "{color:?}");
        }
        let four_two_two = yuv_frame((1920, 1080), Chroma::C422, hd, (1, 1));
        let planes = plane_planes(&four_two_two, &options_of(1920, 1080)).unwrap();
        assert_eq!((planes.u.len(), planes.v.len()), (960 * 540, 960 * 540));
        // An alpha plane that is opaque everywhere changes nothing.
        let mut with_alpha = frame.clone();
        if let PixelData::Yuv8 { alpha, .. } = &mut with_alpha.data {
            *alpha = Some(std::sync::Arc::new(vec![255; 1920 * 1080]));
        }
        let planes = plane_planes(&with_alpha, &options_of(1920, 1080)).unwrap();
        assert_eq!((&planes.y, &planes.u, &planes.v), (&**y, &**u, &**v));
        // 4:4:4: its luma as it is, its chroma made 4:2:0.
        let four_four_four = yuv_frame((1920, 1080), Chroma::C444, hd, (1, 1));
        let planes = plane_planes(&four_four_four, &options_of(1920, 1080)).unwrap();
        assert_eq!(&planes.y, &**y);
        assert_eq!((planes.u.len(), planes.v.len()), (960 * 540, 960 * 540));
        // As RGBA, or with planes that do not fit the size: rendered.
        let rgba = filmcraft_frame::VideoFrame::rgba8(1920, 1080, vec![0; 1920 * 1080 * 4]);
        assert!(plane_planes(&rgba, &options_of(1920, 1080)).is_none());
        let mut short = frame;
        if let PixelData::Yuv8 { planes, .. } = &mut short.data {
            planes[1] = std::sync::Arc::new(vec![128; 10]);
        }
        assert!(plane_planes(&short, &options_of(1920, 1080)).is_none());
    }

    /// M12.50: pictures of other colours, 10 bits and 4:2:2 are made the stream's in their planes much as the RGB
    /// path makes them: BT.601 and full range, as they are, made larger (SD to HD: converted first) and made smaller
    /// (converted after, the bars black), and BT.601 primaries as BT.709's; BT.2020 and HDR still go through RGB.
    #[test]
    fn a_picture_of_other_colours_is_converted_in_its_planes() {
        use filmcraft_color::{ColorInfo, Matrix, Primaries, Range, Transfer};
        use filmcraft_frame::{Chroma, PixelData};
        let hd = ColorInfo::default();
        // Smooth colours across the picture (as in a photographed scene), in the picture's own Y'CbCr.
        let smooth = |(width, height): (u32, u32), chroma: Chroma, color: ColorInfo, bits: u32| {
            let (w, h) = (width as usize, height as usize);
            let (cw, ch) = match chroma {
                Chroma::C420 => (w / 2, h / 2),
                Chroma::C422 => (w / 2, h),
                Chroma::C444 => (w, h),
            };
            // Within R'G'B' at either range and matrix (the RGB path clips what is not).
            let luma: Vec<u32> = (0..w * h)
                .map(|i| (60 + (i % w) * 100 / w + (i / w) * 20 / h) as u32)
                .collect();
            let cb: Vec<u32> = (0..cw * ch)
                .map(|i| (98 + (i % cw) * 60 / cw) as u32)
                .collect();
            let cr: Vec<u32> = (0..cw * ch)
                .map(|i| (158 - (i / cw) * 60 / ch) as u32)
                .collect();
            let data = if bits == 8 {
                let eight = |plane: &[u32]| {
                    std::sync::Arc::new(plane.iter().map(|value| *value as u8).collect::<Vec<u8>>())
                };
                PixelData::Yuv8 {
                    planes: [eight(&luma), eight(&cb), eight(&cr)],
                    chroma,
                    alpha: None,
                }
            } else {
                let wide = |plane: &[u32]| {
                    std::sync::Arc::new(
                        plane
                            .iter()
                            .map(|value| (*value << (bits - 8)) as u16)
                            .collect::<Vec<u16>>(),
                    )
                };
                PixelData::Yuv16 {
                    planes: [wide(&luma), wide(&cb), wide(&cr)],
                    chroma,
                    bits,
                    alpha: None,
                }
            };
            VideoFrame {
                width,
                height,
                data,
                color,
                par: (1, 1),
                pts: filmcraft_time::Tick(0),
            }
        };
        let sd = ColorInfo {
            matrix: Matrix::Bt601,
            ..hd
        };
        let full = ColorInfo {
            range: Range::Full,
            ..hd
        };
        let sd_primaries = ColorInfo {
            primaries: Primaries::Bt601_525,
            ..sd
        };
        let full_sd = ColorInfo {
            range: Range::Full,
            ..sd
        };
        let wide = ColorInfo {
            primaries: Primaries::Bt2020,
            matrix: Matrix::Bt2020Ncl,
            ..hd
        };
        let [hlg, pq] =
            [Transfer::Hlg, Transfer::Pq].map(|transfer| ColorInfo { transfer, ..wide });
        for (size, chroma, color, bits, into) in [
            ((96, 54), Chroma::C420, sd, 8, (96, 54)),
            ((96, 54), Chroma::C420, full, 8, (96, 54)),
            ((96, 54), Chroma::C420, full_sd, 8, (96, 54)),
            ((96, 54), Chroma::C420, sd_primaries, 8, (96, 54)),
            ((96, 54), Chroma::C420, hd, 10, (96, 54)),
            ((96, 54), Chroma::C422, hd, 8, (96, 54)),
            ((96, 54), Chroma::C422, full, 10, (96, 54)),
            // SD made larger (converted first), and a 4:3 picture made smaller into a 16:9 frame (converted after,
            // with bars).
            ((64, 48), Chroma::C420, sd, 8, (192, 108)),
            ((128, 96), Chroma::C420, full, 8, (96, 54)),
            // M12.71: by the table, at the picture's own size first.
            ((96, 54), Chroma::C420, hlg, 10, (96, 54)),
            ((96, 54), Chroma::C422, pq, 10, (96, 54)),
            ((96, 54), Chroma::C444, pq, 12, (96, 54)),
            ((96, 54), Chroma::C420, wide, 8, (96, 54)),
            ((192, 108), Chroma::C420, hlg, 10, (96, 54)),
            ((64, 48), Chroma::C420, pq, 10, (192, 108)),
        ] {
            let frame = smooth(size, chroma, color, bits);
            let options = options_of(into.0, into.1);
            let planes = plane_planes(&frame, &options)
                .unwrap_or_else(|| panic!("{color:?} {chroma:?} {bits} not taken in its planes"));
            let rgb = render_rgb_frame(&frame, &options).unwrap();
            let through_rgb = rgb_to_yuv_as(&rgb, &options, false).unwrap();
            let geometry = target_geometry(
                frame.width,
                frame.height,
                frame.par,
                into.0,
                (into.1, false),
            )
            .unwrap();
            // Bars, where the picture leaves them, are black.
            if geometry.x > 0 {
                assert_eq!((planes.y[0], planes.u[0], planes.v[0]), (16, 128, 128));
            }
            for (name, ours, theirs) in [
                ("luma", &planes.y, &through_rgb.y),
                ("cb", &planes.u, &through_rgb.u),
                ("cr", &planes.v, &through_rgb.v),
            ] {
                // The picture's edges aside (two of its chroma samples, as scaled): the RGB path's chroma there is
                // its own (it does not follow the colours' slope; the planes keep the picture's own chroma).
                let unit = if name == "luma" { 1 } else { 2 };
                let stride = ours.len() / (into.1 as usize / unit);
                let margin = 2
                    * (geometry.width as usize)
                        .div_ceil(size.0 as usize / 2)
                        .max(1);
                let (left, top) = (geometry.x as usize / unit, geometry.y as usize / unit);
                let (right, bottom) = (
                    (geometry.x + geometry.width) as usize / unit,
                    (geometry.y + geometry.height) as usize / unit,
                );
                let inner = |index: usize| {
                    let (x, y) = (index % stride, index / stride);
                    x >= left + margin
                        && y >= top + margin
                        && x + margin < right
                        && y + margin < bottom
                };
                let worst = ours
                    .iter()
                    .zip(theirs.iter())
                    .enumerate()
                    .filter(|(index, _)| inner(*index))
                    .map(|(_, (a, b))| a.abs_diff(*b))
                    .max()
                    .unwrap();
                // (Between a table's points PQ's steep curve is a little off.)
                let most = if color.transfer == Transfer::Pq { 4 } else { 2 };
                assert!(
                    worst <= most,
                    "{color:?} {chroma:?} {bits} {size:?} -> {into:?}: {name} off by {worst}"
                );
            }
        }
    }

    /// RGB colour bars (75 %: white, yellow, cyan, green, magenta, red, blue, black), each `width / 8` wide.
    const BARS: [[u8; 3]; 8] = [
        [191, 191, 191],
        [191, 191, 0],
        [0, 191, 191],
        [0, 191, 0],
        [191, 0, 191],
        [191, 0, 0],
        [0, 0, 191],
        [0, 0, 0],
    ];

    /// The Y'CbCr at 16-235 of an RGB pixel by the matrix whose luma takes `kr` of red and `kb` of blue, unrounded.
    fn bar_colour([r, g, b]: [u8; 3], (kr, kb): (f64, f64)) -> [f64; 3] {
        let [r, g, b] = [r, g, b].map(|value| f64::from(value) / 255.0);
        let luma = kr * r + (1.0 - kr - kb) * g + kb * b;
        [
            16.0 + 219.0 * luma,
            128.0 + 224.0 * (b - luma) / (2.0 * (1.0 - kb)),
            128.0 + 224.0 * (r - luma) / (2.0 * (1.0 - kr)),
        ]
    }

    /// The middle of each bar of `planes` (`width` x `height`), on the middle line: its Y', Cb and Cr.
    fn bar_samples(planes: &YuvPlanes, (width, height): (usize, usize)) -> Vec<[u8; 3]> {
        let bar = width / 8;
        (0..8)
            .map(|index| {
                let x = bar * index + bar / 2;
                let (y, row) = (height / 2, height / 4);
                [
                    planes.y[y * planes.y_stride + x],
                    planes.u[row * planes.uv_stride + x / 2],
                    planes.v[row * planes.uv_stride + x / 2],
                ]
            })
            .collect()
    }

    /// M6.1215: an SD Blu-ray's H.264 (720 x 480, 720 x 576) is made in BT.601 and says so in its VUI (480 lines:
    /// SMPTE 170M's primaries, transfer and matrix; 576 lines: BT.470 System B, G's primaries and matrix), and
    /// (M6.1414) MPEG-2 of that size; HD stays BT.709. RGB colour bars come out with BT.601's values, rendered or from a BT.709 picture's planes;
    /// a BT.601 picture of the stream's size goes through as it is, a BT.709 one is converted.
    #[test]
    fn an_sd_streams_colours_are_bt601() {
        use super::StreamColours;
        use filmcraft_color::{ColorInfo, Matrix, Range};
        use filmcraft_frame::{Chroma, PixelData, VideoFrame};
        let ntsc = options_of(720, 480);
        let pal = HdOptions {
            fps_num: 25,
            fps_den: 1,
            interlaced: true,
            ..options_of(720, 576)
        };
        assert_eq!(ntsc.colours(), StreamColours::NTSC);
        assert_eq!(pal.colours(), StreamColours::PAL);
        for (width, height) in [(1920, 1080), (1440, 1080), (1280, 720), (720, 486)] {
            assert_eq!(options_of(width, height).colours(), StreamColours::HD);
        }
        let mpeg2 = HdOptions {
            codec: super::HdCodec::Mpeg2,
            ..ntsc.clone()
        };
        assert_eq!(mpeg2.colours(), StreamColours::NTSC);

        let (bt601, bt709) = ((0.299, 0.114), (0.2126, 0.0722));
        let hd = options_of(1920, 1080);
        // Rendered RGB: by the stream's matrix.
        for (options, weights) in [(&ntsc, bt601), (&pal, bt601), (&hd, bt709)] {
            let (width, height) = (options.width as usize, options.height as usize);
            let rgb: Vec<u8> = (0..width * height)
                .flat_map(|index| BARS[(index % width) * 8 / width])
                .collect();
            let planes = rgb_to_yuv(&rgb, options).unwrap();
            for (index, sample) in bar_samples(&planes, (width, height))
                .into_iter()
                .enumerate()
            {
                let wanted = bar_colour(BARS[index], weights).map(|value| value.round() as u8);
                assert_eq!(sample, wanted, "{}: bar {index}", options.height);
            }
        }

        // A BT.709 picture's planes made an SD stream's: BT.601's values (within the rounding of the picture's).
        let (w, h) = (1920_usize, 1080_usize);
        let source = |plane: usize, (width, height): (usize, usize)| {
            std::sync::Arc::new(
                (0..width * height)
                    .map(|index| {
                        let colour = BARS[(index % width) * 8 / width];
                        bar_colour(colour, bt709)[plane].round() as u8
                    })
                    .collect::<Vec<u8>>(),
            )
        };
        let frame = VideoFrame {
            width: 1920,
            height: 1080,
            data: PixelData::Yuv8 {
                planes: [
                    source(0, (w, h)),
                    source(1, (w / 2, h / 2)),
                    source(2, (w / 2, h / 2)),
                ],
                chroma: Chroma::C420,
                alpha: None,
            },
            color: ColorInfo::default(),
            par: (1, 1),
            pts: filmcraft_time::Tick(0),
        };
        for options in [&ntsc, &pal] {
            // (A 16:9 picture filling a 16:9 frame.)
            let wide = HdOptions {
                wide: true,
                ..options.clone()
            };
            let (width, height) = (options.width as usize, options.height as usize);
            let planes = plane_planes(&frame, &wide).expect("the planes take it");
            for (index, sample) in bar_samples(&planes, (width, height))
                .into_iter()
                .enumerate()
            {
                let wanted = bar_colour(BARS[index], bt601);
                for (plane, (ours, wanted)) in sample.iter().zip(wanted).enumerate() {
                    assert!(
                        (f64::from(*ours) - wanted).abs() <= 1.5,
                        "{height}: bar {index}, plane {plane}: {ours} for {wanted}"
                    );
                }
            }
        }

        // A BT.601 picture of an SD stream's size as it is; a BT.709 one converted.
        let sd = ColorInfo {
            matrix: Matrix::Bt601,
            range: Range::Limited,
            ..ColorInfo::default()
        };
        let own = yuv_frame((720, 480), Chroma::C420, sd, (8, 9));
        let planes = direct(&own, &ntsc).expect("as it is");
        let PixelData::Yuv8 {
            planes: [y, u, v], ..
        } = &own.data
        else {
            panic!("a Y'CbCr frame")
        };
        assert_eq!((&planes.y, &planes.u, &planes.v), (&**y, &**u, &**v));
        let converted = plane_planes(&own, &ntsc).unwrap();
        assert_eq!((&converted.y, &converted.u), (&**y, &**u));
        let other = yuv_frame((720, 480), Chroma::C420, ColorInfo::default(), (8, 9));
        let converted = plane_planes(&other, &ntsc).unwrap();
        assert_ne!((&converted.y, &converted.u), (&**y, &**u));
    }

    /// M6.1215: the VUI of an SD stream's H.264 says BT.601 (480 lines SMPTE 170M's 6, 6, 6; 576 lines 5, 6, 5) at
    /// 16-235; an HD stream's BT.709 (1, 1, 1), as before.
    #[test]
    fn an_sd_streams_vui_says_bt601() {
        for (options, colours, format) in [
            (options_of(720, 480), (6, (6, 6)), 2),
            (
                HdOptions {
                    fps_num: 25,
                    fps_den: 1,
                    ..options_of(720, 576)
                },
                (5, (5, 6)),
                1,
            ),
            (options_of(1920, 1080), (1, (1, 1)), 5),
        ] {
            let pixels = (options.width * options.height * 3) as usize;
            let still = super::encode_h264_still(&vec![128; pixels], &options).unwrap();
            let sps = crate::h264_sps::first_in_annex_b(&still).expect("an SPS");
            assert_eq!(
                (sps.matrix, sps.primaries_transfer, sps.full_range),
                (Some(colours.0), Some(colours.1), false),
                "{}",
                options.height
            );
            // M6.1226: NTSC and PAL, as NVENC writes them; HD leaves the encoder's own unspecified (its bytes are
            // those of before: the setting is not given).
            assert_eq!(sps.video_format, Some(format), "{}", options.height);
            let given = super::encoder_config(&options).video_format;
            assert_eq!(given, (format != 5).then_some(format), "{}", options.height);
        }
    }

    /// M12.41: the colour conversion shared out among threads makes the same planes as the one that went one pixel
    /// at a time, for any number of threads, odd sizes and both chroma line orders (frame and fields).
    #[test]
    fn the_parallel_colour_conversion_matches_the_reference() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 24) as u8
        };
        for (width, height) in [(1, 1), (2, 2), (3, 5), (17, 9), (64, 130), (321, 241)] {
            let rgb: Vec<u8> = (0..width * height * 3).map(|_| next()).collect();
            // M6.1215: by either matrix.
            for weights in [BT709, BT601] {
                let mut expected = vec![0; width * height];
                fill_luma_reference(&mut expected, &rgb, (width, height), weights).unwrap();
                let size = (width / 2) * (height / 2);
                for workers in [1, 2, 3, 7, 64] {
                    let mut luma = vec![0; width * height];
                    fill_luma_on(&mut luma, &rgb, (width, height), (workers, weights)).unwrap();
                    assert_eq!(luma, expected, "{width}x{height} on {workers}");
                    for fields in [false, true] {
                        let (mut u, mut v) = (vec![0; size], vec![0; size]);
                        let how = (fields, weights);
                        fill_chroma_reference(&mut u, &mut v, &rgb, (width, height), how).unwrap();
                        let (mut cb, mut cr) = (vec![0; size], vec![0; size]);
                        fill_chroma_on((&mut cb, &mut cr), &rgb, (width, height), how, workers)
                            .unwrap();
                        assert_eq!(
                            (cb, cr),
                            (u, v),
                            "{width}x{height} fields {fields} on {workers}"
                        );
                    }
                }
            }
        }
        // A picture shorter than its size says is refused, as before.
        let mut luma = vec![0; 4];
        assert!(fill_luma_on(&mut luma, &[0; 9], (2, 2), (2, BT709)).is_none());
    }
    use crate::TICKS_PER_SECOND;
    use craft_video::h264::{
        Encoder, EncoderConfig, PacketFormat, Preset, Profile, RateControl, YuvFrame,
    };
    use filmcraft_time::Tick;
    use std::fs;
    use std::path::PathBuf;

    /// Create a temporary file path for tests.
    fn temp_path(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "disccraft_hd_{}_{}_{}.bin",
            name,
            std::process::id(),
            nanos
        ))
    }

    /// M6.1114: a photo is made the stream's picture once, not for every picture of its title, also packed for the hardware's
    /// encoder and under "Use Frame Blending" (which mixed it with itself), and as it was.
    #[test]
    fn a_photo_is_scaled_once_for_its_title() {
        let dir = disccraft_test_support::TempDir::new("transcode-photo-once").unwrap();
        let path = dir.path().join("photo.png");
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 1200, 900);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        let pixels: Vec<u8> = (0..1200 * 900 * 3).map(|at| (at * 7 % 251) as u8).collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        let source = super::Source::open(&path).unwrap();
        for frame_blend in [false, true] {
            let mut options = test_options(640, 360);
            options.rendering.frame_blend = frame_blend;
            let frame = source.video_frame(Tick(0)).unwrap();
            let rgb = super::render_rgb_frame(&frame, &options).unwrap();
            let expected = super::rgb_to_yuv_as(&rgb, &options, false).unwrap();
            let mut places = Vec::new();
            super::each_planes(
                (&source, Tick(0), 12),
                (&options, None),
                Some((640, 360)),
                &mut |index, planes, packed| {
                    if index == 0 {
                        // (The ones behind it are made meanwhile: none takes the place of one that is gone.)
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        assert!(planes.y == expected.y && planes.u == expected.u);
                    }
                    places.push((planes.y.as_ptr(), packed.map(<[u8]>::as_ptr)));
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(places.len(), 12);
            places.dedup();
            assert_eq!(
                places.len(),
                1,
                "made again (frame blending: {frame_blend})"
            );
        }
    }

    /// Default options for small tests.
    fn test_options(width: u32, height: u32) -> HdOptions {
        HdOptions {
            width,
            height,
            fps_num: 24,
            fps_den: 1,
            target_kbps: 1000,
            max_kbps: 2000,
            codec: super::HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        }
    }

    /// 16:9 source fills a 16:9 HD frame.
    #[test]
    fn geometry_16_9_full() {
        let geometry = target_geometry(1280, 720, (1, 1), 1920, (1080, false)).unwrap();
        assert_eq!(
            (geometry.x, geometry.y, geometry.width, geometry.height),
            (0, 0, 1920, 1080)
        );
    }

    /// M12.26: scaled as fields, each output line takes only lines of its own field: a picture whose top field is
    /// white and bottom field black gives white even lines and black odd ones (scaled as a frame, every line is a
    /// grey mix of the two).
    #[test]
    fn fields_are_scaled_each_on_its_own() {
        let (sw, sh) = (64_u32, 108_u32);
        let rgba: Vec<u8> = (0..sh)
            .flat_map(|row| {
                let value = if row % 2 == 0 { 255 } else { 0 };
                (0..sw).flat_map(move |_| [value, value, value, 255])
            })
            .collect();
        let fields =
            super::render_rgb_fields_at(&rgba, (sw, sh), (0, 0, 32, 48), (32, 48)).unwrap();
        let frame = super::render_rgb_at(&rgba, (sw, sh), (0, 0, 32, 48), (32, 48)).unwrap();
        for row in 0..48_usize {
            let value = fields[row * 32 * 3];
            if row % 2 == 0 {
                assert_eq!(value, 255, "row {row}");
            } else {
                assert_eq!(value, 0, "row {row}");
            }
        }
        assert!(
            (1..47).any(|row: usize| (20..235).contains(&frame[row * 32 * 3])),
            "scaled as a frame, the fields mix"
        );
        // A letterboxed picture starting on an odd line: the lines keep their field.
        let boxed = super::render_rgb_fields_at(&rgba, (sw, sh), (0, 7, 32, 33), (32, 48)).unwrap();
        for row in 7..40_usize {
            let expected = if row % 2 == 0 { 255 } else { 0 };
            assert_eq!(boxed[row * 32 * 3], expected, "boxed row {row}");
        }
    }

    /// M6.393: HDV's 1440 x 1080 is shown 16:9: a 16:9 source fills it, a 4:3 one is pillarboxed to 1080 pixels
    /// (1440 shown).
    #[test]
    fn geometry_of_the_hdv_frame() {
        let full = target_geometry(1920, 1080, (1, 1), 1440, (1080, false)).unwrap();
        assert_eq!(
            (full.x, full.y, full.width, full.height),
            (0, 0, 1440, 1080)
        );
        let boxed = target_geometry(640, 480, (1, 1), 1440, (1080, false)).unwrap();
        assert_eq!(
            (boxed.x, boxed.y, boxed.width, boxed.height),
            (180, 0, 1080, 1080)
        );
    }

    /// 4:3 source is pillarboxed in a 16:9 HD frame.
    #[test]
    fn geometry_4_3_pillarbox() {
        let geometry = target_geometry(640, 480, (1, 1), 1920, (1080, false)).unwrap();
        assert_eq!(
            (geometry.x, geometry.y, geometry.width, geometry.height),
            (240, 0, 1440, 1080)
        );
    }

    /// M6.953: whatever the picture's shape, its sides are on whole samples of the colour, and it is made from the decoded
    /// planes: a film of 2.4:1 or 1.85:1, a phone's upright video, a shape a hair off the frame's (which fills it), and a
    /// picture as wide as the frame, which keeps its lines (820 of 818 would have scaled them all).
    #[test]
    fn a_picture_between_bars_is_made_from_its_planes() {
        use filmcraft_color::ColorInfo;
        use filmcraft_frame::{Chroma, PixelData, VideoFrame};
        use std::sync::Arc;
        for ((width, height), output, place) in [
            ((1280, 534), 1920, (0, 140, 1920, 800)),
            ((1998, 1080), 1920, (0, 22, 1920, 1036)),
            ((1080, 1920), 1920, (656, 0, 608, 1080)),
            ((1366, 768), 1920, (0, 0, 1920, 1080)),
            ((1920, 818), 1920, (0, 130, 1920, 818)),
            ((1280, 534), 1440, (0, 140, 1440, 800)),
            ((640, 480), 1440, (180, 0, 1080, 1080)),
        ] {
            let g = target_geometry(width, height, (1, 1), output, (1080, false)).unwrap();
            let name = format!("{width} x {height} on {output}");
            assert_eq!((g.x, g.y, g.width, g.height), place, "{name}");
            let (w, h) = (width as usize, height as usize);
            let frame = VideoFrame {
                width,
                height,
                data: PixelData::Yuv8 {
                    planes: [
                        Arc::new(vec![128; w * h]),
                        Arc::new(vec![128; w * h / 4]),
                        Arc::new(vec![128; w * h / 4]),
                    ],
                    chroma: Chroma::C420,
                    alpha: None,
                },
                color: ColorInfo::default(),
                par: (1, 1),
                pts: filmcraft_time::Tick(0),
            };
            let planes = super::plane_planes(&frame, &test_options(output, 1080));
            assert!(planes.is_some(), "{name} through RGB");
        }
    }

    /// Anamorphic DVD 16:9 source fills HD width.
    #[test]
    fn geometry_dvd_16_9_full_width() {
        let geometry = target_geometry(720, 480, (40, 33), 1920, (1080, false)).unwrap();
        assert_eq!(geometry.width, 1920);
        assert!(geometry.height >= 1050 && geometry.height <= 1080);
    }

    /// White RGB maps to BT.709 limited-range white.
    #[test]
    fn yuv_white() {
        let rgb = vec![255u8; 2 * 2 * 3];
        let planes = rgb_to_yuv(&rgb, &test_options(2, 2)).unwrap();
        assert_eq!(planes.y[0], 235);
        assert_eq!(planes.u[0], 128);
        assert_eq!(planes.v[0], 128);
    }

    /// Black RGB maps to BT.709 limited-range black.
    #[test]
    fn yuv_black() {
        let rgb = vec![0u8; 2 * 2 * 3];
        let planes = rgb_to_yuv(&rgb, &test_options(2, 2)).unwrap();
        assert_eq!(planes.y[0], 16);
        assert_eq!(planes.u[0], 128);
        assert_eq!(planes.v[0], 128);
    }

    /// M12.37: the chroma of an interlaced frame whose fields stay apart is subsampled within each field: with the
    /// top field red and the bottom field blue, the chroma lines alternate red and blue, where whole frames mix
    /// them into one purple.
    #[test]
    fn yuv_of_fields_keeps_each_fields_colour() {
        let (width, height) = (4, 8);
        let rgb: Vec<u8> = (0..width * height)
            .flat_map(|index| {
                if (index / width) % 2 == 0 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            })
            .collect();
        let options = test_options(4, 8);
        let fields = rgb_to_yuv_as(&rgb, &options, true).unwrap();
        let (red, blue) = (
            chroma_u8([255.0, 0.0, 0.0], BT709),
            chroma_u8([0.0, 0.0, 255.0], BT709),
        );
        for line in 0..4 {
            let expected = if line % 2 == 0 { red } else { blue };
            assert_eq!(
                (fields.u[line * 2], fields.v[line * 2]),
                expected,
                "line {line}"
            );
        }
        let frames = rgb_to_yuv(&rgb, &options).unwrap();
        assert!((0..4).all(|line| (frames.u[line * 2], frames.v[line * 2]) != red));
    }

    /// Index round-trips through write and read.
    #[test]
    fn index_round_trip() {
        let path = temp_path("index");
        let units = vec![
            AccessUnit {
                offset: 0,
                len: 10,
                pts: 0,
                dts: -1,
                keyframe: true,
            },
            AccessUnit {
                offset: 10,
                len: 20,
                pts: 3750,
                dts: 0,
                keyframe: false,
            },
        ];
        write_h264_index(&path, &units).unwrap();
        let read = read_h264_index(&path).unwrap();
        assert_eq!(read, units);
        let _ = fs::remove_file(&path);
    }

    /// M6.997: a length the file does not have is an error, and nothing that long is asked for.
    #[test]
    fn a_unit_is_read_up_to_the_end_of_the_file() {
        let dir = disccraft_test_support::TempDir::new("hd-unit").unwrap();
        let path = dir.path().join("es.264");
        std::fs::write(&path, b"0123456789").unwrap();
        let mut file = std::fs::File::open(&path).unwrap();
        assert_eq!(super::read_unit(&mut file, 2, 3).unwrap(), b"234");
        assert_eq!(super::read_unit(&mut file, 9, 0).unwrap(), b"");
        // Lengths a damaged index has.
        for (offset, len) in [(0, 11), (5, 64 << 20), (1 << 40, 1)] {
            let error = super::read_unit(&mut file, offset, len).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof, "{error}");
        }
        // M6.1573: one no picture has is not read, however long the file is.
        file.set_len(1 << 30).unwrap_or_default();
        for len in [(64 << 20) + 1, u32::MAX] {
            let error = super::read_unit(&mut file, 5, len).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
        }
    }

    /// Truncated index files are rejected.
    #[test]
    fn index_truncated() {
        let path = temp_path("truncated");
        let units = vec![AccessUnit {
            offset: 0,
            len: 1,
            pts: 0,
            dts: 0,
            keyframe: true,
        }];
        write_h264_index(&path, &units).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        let error = read_h264_index(&path).unwrap_err();
        assert!(matches!(error, crate::TranscodeError::Unsupported(_)));
        let _ = fs::remove_file(&path);
    }

    /// Six seconds at 24000/1001 yields 144 frames (143.86, the nearest).
    #[test]
    fn a_range_is_cut_to_the_source() {
        let total = Tick(10 * TICKS_PER_SECOND);
        let at = |seconds: i64| Tick(seconds * TICKS_PER_SECOND);
        assert_eq!(
            super::source_range(total, (Tick(0), None)),
            (Tick(0), total)
        );
        assert_eq!(
            super::source_range(total, (at(2), Some(at(5)))),
            (at(2), at(3))
        );
        assert_eq!(
            super::source_range(total, (at(8), Some(at(20)))),
            (at(8), at(2))
        );
        assert_eq!(super::source_range(total, (at(12), None)), (total, Tick(0)));
        assert_eq!(
            super::source_range(total, (at(5), Some(at(3)))),
            (at(5), Tick(0))
        );
    }

    /// Six seconds at 23.976 are 144 frames.
    #[test]
    fn frame_count_six_seconds() {
        let ticks = 6 * TICKS_PER_SECOND;
        let options = HdOptions {
            width: 1920,
            height: 1080,
            fps_num: 24000,
            fps_den: 1001,
            target_kbps: 1000,
            max_kbps: 2000,
            codec: super::HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        };
        assert_eq!(frame_count(Tick(ticks), &options).unwrap(), 144);
    }

    /// Direct encoder smoke test produces at least one keyframe.
    #[test]
    fn encoder_produces_keyframe() {
        let mut config = EncoderConfig::new(64, 64, 24, 1);
        config.profile = Profile::High;
        config.preset = Preset::Balanced;
        config.rate = RateControl::Vbr {
            target_kbps: 1000,
            max_kbps: 2000,
        };
        config.keyint = 24;
        config.bframes = 2;
        config.slices = 4;
        config.aud = true;
        config.level = Some(41);
        config.format = PacketFormat::AnnexB;

        let mut encoder = Encoder::new(config).unwrap();
        let y = vec![16u8; 64 * 64];
        let u = vec![128u8; 32 * 32];
        let v = vec![128u8; 32 * 32];
        let mut keyframes = 0;

        for pts in 0i64..3 {
            let frame = YuvFrame {
                y: &y,
                u: &u,
                v: &v,
                y_stride: 64,
                uv_stride: 32,
            };
            let packets = encoder.encode(&frame, pts).unwrap();
            for packet in packets {
                if packet.keyframe {
                    keyframes += 1;
                }
            }
        }
        for packet in encoder.flush() {
            if packet.keyframe {
                keyframes += 1;
            }
        }
        assert!(keyframes >= 1);
    }

    fn mpeg2_options(fps_num: u32, fps_den: u32) -> HdOptions {
        HdOptions {
            width: 1920,
            height: 1080,
            fps_num,
            fps_den,
            target_kbps: 25_000,
            max_kbps: 35_000,
            codec: super::HdCodec::Mpeg2,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: false,
            preset: Default::default(),
        }
    }

    /// M6.889: a Blu-ray's MPEG-2 GOPs are an I picture and whole B B P groups, as many as stay under a second.
    #[test]
    fn mpeg2_gops_stay_under_a_second() {
        for (num, den, (width, height), gop) in [
            (24_000, 1001, (1920, 1080), 22),
            (24, 1, (1280, 720), 22),
            (25, 1, (1920, 1080), 22),
            (30_000, 1001, (1440, 1080), 28),
            (50, 1, (1280, 720), 49),
            (60_000, 1001, (1280, 720), 58),
        ] {
            let options = HdOptions {
                width,
                height,
                ..mpeg2_options(num, den)
            };
            let (config, _) = super::mpeg2_config(&options).unwrap();
            assert_eq!(config.gop_size, gop, "{num}/{den}");
        }
    }

    /// M10.14: with the MPEG-2 codec the pictures become an MP@HL sequence, one access unit a picture, a key frame
    /// where a GOP starts with its sequence header. M12.33: in decoding order, two B pictures between the reference
    /// pictures (each shown at its place, decoded a frame before its place in decoding order).
    #[test]
    fn mpeg2_frames_are_one_unit_a_picture() {
        let options = mpeg2_options(25, 1);
        let mut frames = super::H264Frames::new(&options).unwrap();
        let mut rgb = vec![40_u8; 1920 * 1080 * 3];
        for index in 0..23_usize {
            // Something moves, so the P pictures are not empty.
            for value in rgb.iter_mut().skip(index * 3000).take(3000) {
                *value = 200;
            }
            frames.push_rgb(&rgb).unwrap();
        }
        let (data, units) = frames.finish().unwrap();
        assert_eq!(units.len(), 23);
        // I0 P3 B1 B2 P6 B4 B5 ... P21 B19 B20 (M6.889: a closed GOP of 22), and I22.
        let mut shown = vec![0];
        shown.extend((1..8).flat_map(|group| [3 * group, 3 * group - 2, 3 * group - 1]));
        shown.push(22);
        for (index, (unit, place)) in units.iter().zip(shown).enumerate() {
            // 25 frames a second: 3600 ticks of 90 kHz a frame.
            assert_eq!(unit.pts, place * 3600, "unit {index}");
            assert_eq!(unit.dts, (index as i64 - 1) * 3600, "unit {index}");
            assert!(unit.dts <= unit.pts);
            assert_eq!(unit.keyframe, place % 22 == 0, "unit {index}");
            let start = unit.offset as usize;
            let bytes = &data[start..start + unit.len as usize];
            let expected: &[u8] = if unit.keyframe {
                // Sequence header: 1920 x 1080, 16:9, 25 frames a second.
                &[0, 0, 1, 0xB3, 0x78, 0x04, 0x38, 0x33]
            } else {
                &[0, 0, 1, 0x00]
            };
            assert!(bytes.starts_with(expected), "unit {index}");
        }
        assert_eq!(
            units.last().map(|unit| unit.offset + u64::from(unit.len)),
            Some(data.len() as u64)
        );
    }

    /// M6.1631: the pictures given to an encoder of frames stop with [`crate::TranscodeError::Stopped`] once the conversions
    /// are asked to stop, in H.264 and in MPEG-2, as the conversions of a file do at each picture: a menu whose picture
    /// stands still under its sound went on to its end (the estimate's 4.5 seconds of each of a Blu-ray's menus, and the
    /// build's whole menu), so a build stopped then waited for all of them. Here this thread's are stopped
    /// ([`crate::unless`]: the other tests' are not).
    #[test]
    fn the_pictures_of_an_encoder_of_frames_stop_when_asked() {
        let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let rgb = vec![40_u8; 1920 * 1080 * 3];
        for options in [options_of(1920, 1080), mpeg2_options(25, 1)] {
            let mut frames = super::H264Frames::new(&options).unwrap();
            crate::unless(&stopped, || frames.push_rgb(&rgb)).unwrap();
            stopped.store(true, std::sync::atomic::Ordering::Relaxed);
            let asked = crate::unless(&stopped, || frames.push_rgb(&rgb));
            assert!(
                matches!(asked, Err(crate::TranscodeError::Stopped)),
                "{asked:?}"
            );
            let again = crate::unless(&stopped, || frames.push_again());
            assert!(
                matches!(again, Err(crate::TranscodeError::Stopped)),
                "{again:?}"
            );
            stopped.store(false, std::sync::atomic::Ordering::Relaxed);
            frames.push_rgb(&rgb).unwrap();
            let (_, units) = frames.finish().unwrap();
            assert_eq!(units.len(), 2, "{:?}", options.codec);
        }
    }

    /// M6.875: an H.264 GOP on each slide's first frame, whatever lies between them, with every frame's time in its
    /// place. A start right after another one is left out (two IDR pictures in a row).
    #[test]
    fn h264_frames_start_a_gop_on_each_slide() {
        let options = super::HdOptions {
            width: 320,
            height: 180,
            target_kbps: 2_000,
            max_kbps: 4_000,
            codec: super::HdCodec::H264,
            ..mpeg2_options(24_000, 1001)
        };
        for fields in [None, Some(true)] {
            let options = super::HdOptions {
                interlaced: fields.is_some(),
                height: if fields.is_some() { 192 } else { 180 },
                ..options.clone()
            };
            let mut frames = super::H264Frames::of_fields(&options, fields).unwrap();
            frames.set_gop_starts(&[0, 1, 16, 19, 52, 53]).unwrap();
            let size = options.width as usize * options.height as usize * 3;
            for index in 0..80_usize {
                let rgb: Vec<u8> = (0..size).map(|at| (at / 7 + index * 5) as u8).collect();
                frames.push_rgb(&rgb).unwrap();
            }
            let (data, units) = frames.finish().unwrap();
            assert!(
                data.starts_with(&[0, 0, 0, 1, 9]),
                "an access unit delimiter"
            );
            let at = |frame: i64| super::frame_time_to_90k(frame, &options).unwrap();
            let mut times: Vec<i64> = units.iter().map(|unit| unit.pts).collect();
            times.sort_unstable();
            assert_eq!(times, (0..80).map(at).collect::<Vec<_>>());
            let keys: Vec<i64> = units
                .iter()
                .filter(|unit| unit.keyframe)
                .map(|unit| unit.pts)
                .collect();
            assert_eq!(keys, [0, 16, 19, 43, 52, 76].map(at));
            for pair in units.windows(2) {
                assert!(pair[0].dts < pair[1].dts, "{pair:?}");
                assert_eq!(pair[0].offset + u64::from(pair[0].len), pair[1].offset);
            }
            assert!(units.iter().all(|unit| unit.dts <= unit.pts));
        }
    }

    /// M6.1313: an SD Blu-ray's H.264 says the format's pixel shapes (10:11 and 40:33 on NTSC, 12:11 and 16:11 on PAL;
    /// they had been 8:9, 32:27, 16:15 and 64:45), by the numbers of table E-1 once its HRD is written (3, 5, 2 and 4,
    /// where the encoder gives them as an Extended_SAR: the set says no Extended_SAR of a shape the table has), and an
    /// NTSC one's pictures without an order of their own are coded bottom field first, a PAL one's top field first. An
    /// HD stream's stay top field first, 1:1 (1440 x 1080's 4:3, said as 14).
    #[test]
    fn an_sd_blu_ray_s_h264_has_encores_pixels_and_fields() {
        use craft_video::h264::FieldOrder;
        for (size, wide, shape, number, order) in [
            ((720, 480), false, (10, 11), 3, FieldOrder::BottomFirst),
            ((720, 480), true, (40, 33), 5, FieldOrder::BottomFirst),
            ((720, 576), false, (12, 11), 2, FieldOrder::TopFirst),
            ((720, 576), true, (16, 11), 4, FieldOrder::TopFirst),
            ((1920, 1080), false, (1, 1), 1, FieldOrder::TopFirst),
            ((1440, 1080), true, (4, 3), 14, FieldOrder::TopFirst),
        ] {
            let options = HdOptions {
                interlaced: true,
                wide,
                fps_num: if size.1 == 480 { 30_000 } else { 25 },
                fps_den: if size.1 == 480 { 1001 } else { 1 },
                ..test_options(size.0, size.1)
            };
            assert_eq!(
                super::encoder_config(&options).interlaced,
                Some(order),
                "{size:?}"
            );
            // A source's own order is kept.
            for top_first in [true, false] {
                let config = super::h264_config(&options, Some(top_first));
                assert_eq!(config.interlaced, Some(super::field_order(top_first)));
            }
            let mut frames = super::H264Frames::new(&options).unwrap();
            let rgb = vec![90_u8; size.0 as usize * size.1 as usize * 3];
            frames.push_rgb(&rgb).unwrap();
            let (data, units) = frames.finish().unwrap();
            let set = crate::h264_hrd::parameter_set(&data).unwrap();
            let own = crate::h264_sps::parse(&set[1..]).unwrap();
            assert_eq!(own.pixel_aspect, Some(shape), "{size:?} {wide}");
            let given = crate::h264_sps::table_aspect(&set[1..]).map(|(_, number)| number);
            assert!(given.is_none_or(|given| given == number), "{given:?}");
            let hrd = crate::h264_hrd::Hrd::new(&set, &units).unwrap();
            let first = &data[..units[0].len as usize];
            let written = hrd.write(0, first).unwrap();
            let made = crate::h264_hrd::parameter_set(&written).unwrap();
            let sps = crate::h264_sps::parse(&made[1..]).unwrap();
            assert_eq!(sps.pixel_aspect, Some(shape), "{size:?} {wide}");
            assert_eq!(crate::h264_sps::table_aspect(&made[1..]), None);
        }
    }

    /// M6.1316: an SD Blu-ray's picture lies in the frame as on a DVD, as Encore places a title's video there (H.264 and
    /// MPEG-2): 640 x 480 in the middle 704 of the 720 pixels (it had filled all 720, 2 % wider than the 10:11 the
    /// stream says), a 16:9 one on a 4:3 title 720 wide between bars of 56 lines (60 before), 4:3 on a 16:9 title 528
    /// wide (540 before), and one the frame's own all of it (720 x 480 of 10:11 had been 468 lines between bars; of 8:9
    /// as before). An HD frame's are as before.
    #[test]
    fn an_sd_blu_ray_s_picture_lies_as_on_a_dvd() {
        use crate::Standard::{Ntsc, Pal};
        for (source, par, (standard, wide), placed, moved) in [
            ((640, 480), (1, 1), (Ntsc, false), (8, 0, 704, 480), true),
            ((640, 480), (1, 1), (Pal, false), (8, 0, 704, 576), true),
            ((1920, 1080), (1, 1), (Ntsc, false), (0, 56, 720, 368), true),
            ((640, 480), (1, 1), (Ntsc, true), (96, 0, 528, 480), true),
            ((1920, 1080), (1, 1), (Ntsc, true), (8, 0, 704, 480), true),
            ((720, 480), (10, 11), (Ntsc, false), (0, 0, 720, 480), true),
            ((720, 480), (8, 9), (Ntsc, false), (0, 0, 720, 480), false),
            ((704, 480), (10, 11), (Ntsc, false), (8, 0, 704, 480), true),
        ] {
            let lines = if standard == Ntsc { 480 } else { 576 };
            let g = target_geometry(source.0, source.1, par, 720, (lines, wide)).unwrap();
            assert_eq!(
                (g.x, g.y, g.width, g.height),
                placed,
                "{source:?} {par:?} {standard:?} {wide}"
            );
            // M6.1307: a DVD's is to the nearest two pixels, a 4:3 one on PAL 702 from pixel 9.
            let dvd = if (source, standard, wide) == ((640, 480), Pal, false) {
                (9, 0, 702, 576)
            } else {
                placed
            };
            assert_eq!(
                crate::place_on_a_dvd(source, par, (standard, wide)),
                Some(dvd)
            );
            assert_eq!(
                super::sd_picture_moved(source, par, (standard, wide)),
                moved,
                "{source:?} {par:?} {standard:?} {wide}"
            );
        }
        let g = target_geometry(640, 480, (1, 1), 1920, (1080, false)).unwrap();
        assert_eq!((g.x, g.y, g.width, g.height), (240, 0, 1440, 1080));
    }

    /// M6.1316: of a stream whose fields are two moments, an NTSC SD Blu-ray's made of pictures of their own times (a
    /// faster source's, the moments of one interlaced at another rate) are the bottom one first, as Encore's; an
    /// interlaced source at the stream's rate keeps its own order, and the others (PAL, HD) are the top one first.
    #[test]
    fn an_ntsc_sd_blu_ray_makes_its_fields_the_bottom_one_first() {
        use crate::stream_fields::FieldsFrom;
        let ntsc = HdOptions {
            interlaced: true,
            fps_num: 30_000,
            fps_den: 1001,
            ..test_options(720, 480)
        };
        let pal = HdOptions {
            interlaced: true,
            fps_num: 25,
            fps_den: 1,
            ..test_options(720, 576)
        };
        let hd = HdOptions {
            interlaced: true,
            fps_num: 30_000,
            fps_den: 1001,
            ..test_options(1920, 1080)
        };
        for (options, made) in [(&ntsc, false), (&pal, true), (&hd, true)] {
            for from in [FieldsFrom::Frames, FieldsFrom::Moments] {
                assert_eq!(super::stream_top_first(Some(from), options), Some(made));
            }
            for own in [true, false] {
                let kept = super::stream_top_first(Some(FieldsFrom::Fields(own)), options);
                assert_eq!(kept, Some(own));
            }
            assert_eq!(super::stream_top_first(None, options), None);
        }
    }

    #[test]
    fn mpeg2_still_is_one_sequence_with_its_end() {
        let options = mpeg2_options(30_000, 1001);
        let rgb = vec![90_u8; 1920 * 1080 * 3];
        let data = super::encode_h264_still(&rgb, &options).unwrap();
        assert!(data.starts_with(&[0, 0, 1, 0xB3, 0x78, 0x04, 0x38, 0x34]));
        assert!(data.ends_with(&[0, 0, 1, 0xB7]));
        // One picture.
        let pictures = data.windows(4).filter(|w| *w == [0, 0, 1, 0]).count();
        assert_eq!(pictures, 1);
    }

    /// M6.1159: noise takes more than twice as much at the quantiser of a menu's text as a picture may be at level 4.1.
    #[test]
    fn a_still_is_no_larger_than_its_level_allows() {
        let options = test_options(1280, 720);
        let mut seed = 1_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let rgb: Vec<u8> = (0..1280 * 720 * 3).map(|_| noise()).collect();
        let finest = super::still_at(
            &super::rgb_to_yuv(&rgb, &options).unwrap(),
            &options,
            super::STILL_QP,
        );
        assert!(finest.unwrap().len() > 691_200);
        let still = super::encode_h264_still(&rgb, &options).unwrap();
        assert!((600_000..691_200).contains(&still.len()), "{}", still.len());
    }

    /// M10.39: MPEG-2 for the progressive formats too, as progressive sequences at their rates; only a Blu-ray's
    /// formats (not 720 lines at 25, nor 1080 at 59.94 frames).
    #[test]
    fn mpeg2_is_a_blu_rays_formats() {
        for (options, code) in [
            (mpeg2_options(24_000, 1001), 1),
            (mpeg2_options(24, 1), 2),
            (
                HdOptions {
                    width: 1280,
                    height: 720,
                    ..mpeg2_options(60_000, 1001)
                },
                7,
            ),
            (
                HdOptions {
                    width: 1280,
                    height: 720,
                    ..mpeg2_options(50, 1)
                },
                6,
            ),
            (
                HdOptions {
                    width: 1440,
                    ..mpeg2_options(24_000, 1001)
                },
                1,
            ),
        ] {
            let rgb = vec![90_u8; options.width as usize * options.height as usize * 3];
            let data = super::encode_h264_still(&rgb, &options).unwrap();
            assert_eq!(data[7] & 0x0F, code, "{options:?}");
            // The sequence extension (after the sequence header and, since M6.739, its non-intra matrix):
            // progressive_sequence.
            let extension = data.windows(4).position(|w| w == [0, 0, 1, 0xB5]).unwrap();
            assert_eq!(extension, 76, "{options:?}");
            assert_eq!(data[extension + 5] & 0x08, 0x08, "{options:?}");
        }
        for options in [
            HdOptions {
                width: 1280,
                height: 720,
                ..mpeg2_options(25, 1)
            },
            mpeg2_options(60_000, 1001),
            mpeg2_options(50, 1),
        ] {
            assert!(super::H264Frames::new(&options).is_err(), "{options:?}");
        }
        // More than a Blu-ray's 40 Mbps of video.
        let fast = HdOptions {
            max_kbps: 45_000,
            ..mpeg2_options(25, 1)
        };
        assert!(super::H264Frames::new(&fast).is_err());
    }

    /// M6.1250: a target above the peak is taken only for a part encoded again like another encode.
    #[test]
    fn a_target_above_the_peak_is_taken_only_when_asked() {
        let options = HdOptions {
            codec: super::HdCodec::Mpeg2,
            target_kbps: 45_000,
            ..options_of(1920, 1080)
        };
        assert!(super::validate_options(&options, false).is_err());
        assert!(super::validate_options(&options, true).is_ok());
        let none = HdOptions {
            target_kbps: 0,
            ..options
        };
        assert!(super::validate_options(&none, true).is_err());
    }
}

#[cfg(test)]
mod render_tests {
    use super::{Geometry, render_rgb, sample_bilinear, source_coordinate, write_rgb};

    /// The per-pixel renderer [`render_rgb`] replaced, as the reference.
    fn reference_render(
        rgba: &[u8],
        source_width: u32,
        source_height: u32,
        geometry: Geometry,
        output_width: u32,
        output_height: u32,
    ) -> Option<Vec<u8>> {
        let width = usize::try_from(output_width).ok()?;
        let height = usize::try_from(output_height).ok()?;
        let size = width.checked_mul(height)?.checked_mul(3)?;
        let mut rgb = vec![0u8; size];

        let end_x = geometry.x.checked_add(geometry.width)?;
        let end_y = geometry.y.checked_add(geometry.height)?;
        for y in geometry.y..end_y {
            for x in geometry.x..end_x {
                let sx = source_coordinate(x, geometry.x, geometry.width, source_width);
                let sy = source_coordinate(y, geometry.y, geometry.height, source_height);
                let pixel = sample_bilinear(rgba, source_width, source_height, sx, sy)?;
                write_rgb(&mut rgb, output_width, y, x, pixel)?;
            }
        }
        Some(rgb)
    }

    /// The fast renderer gives the per-pixel one's bytes: scaled up and down, letterboxed and pillarboxed, with
    /// see-through pixels, and with the odd sizes of one row or column.
    #[test]
    fn the_fast_renderer_matches_the_per_pixel_one() {
        let mut seed = 7_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as u8
        };
        for &(sw, sh, ow, oh, geometry) in &[
            (
                64_u32,
                36_u32,
                192_u32,
                108_u32,
                (0_u32, 0_u32, 192_u32, 108_u32),
            ),
            (200, 150, 96, 54, (12, 0, 72, 54)),
            (50, 20, 80, 60, (0, 14, 80, 32)),
            (1, 1, 7, 5, (1, 1, 5, 3)),
            (9, 1, 3, 3, (0, 1, 3, 1)),
        ] {
            let pixels = usize::try_from(sw * sh * 4).unwrap_or(0);
            let rgba: Vec<u8> = (0..pixels).map(|_| next()).collect();
            let (x, y, width, height) = geometry;
            let geometry = Geometry {
                x,
                y,
                width,
                height,
            };
            let fast = render_rgb(&rgba, sw, sh, geometry, ow, oh);
            let reference = reference_render(&rgba, sw, sh, geometry, ow, oh);
            assert!(fast.is_some());
            assert_eq!(fast, reference, "{sw}x{sh} into {ow}x{oh}");
        }
        // Too little source data is refused, not read past.
        let geometry = Geometry {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        };
        assert_eq!(render_rgb(&[0; 12], 4, 4, geometry, 4, 4), None);
    }

    /// M6.951: the two-by-two sampling keeps a picture's brightness (each of its two steps cut its result to a whole level,
    /// which made every picture 1 to 1.5 levels darker), through the planes and through RGB, as frames and as fields.
    #[test]
    fn two_by_two_sampling_keeps_the_brightness() {
        let (sw, sh) = (960_usize, 540_usize);
        let mut seed = 11_u32;
        let luma: Vec<u8> = (0..sw * sh)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                60 + (seed >> 16) as u8 % 120
            })
            .collect();
        let mean = |samples: &[u8]| {
            samples.iter().map(|v| f64::from(*v)).sum::<f64>() / samples.len() as f64
        };
        let rgba: Vec<u8> = luma.iter().flat_map(|v| [*v, *v, *v, 255]).collect();
        for (ow, oh) in [(720_usize, 480_usize), (1280, 720)] {
            let size = (ow as u32, oh as u32);
            for fields in [false, true] {
                let mut plane = vec![0_u8; ow * oh];
                let place = (0, 0, ow, oh);
                super::scale_plane_bilinear_as(&luma, (sw, sh), &mut plane, ow, place, fields)
                    .unwrap();
                let source = (sw as u32, sh as u32);
                let place = (0, 0, size.0, size.1);
                let rgb = if fields {
                    super::render_rgb_fields_at(&rgba, source, place, size).unwrap()
                } else {
                    super::render_rgb_at(&rgba, source, place, size).unwrap()
                };
                for made in [&plane, &rgb] {
                    let off = mean(made) - mean(&luma);
                    assert!(off.abs() < 0.1, "{ow} x {oh}, fields {fields}: {off:.2}");
                }
            }
        }
    }

    /// M6.951: the picture's centre stays its centre and its sides its sides: each new pixel is taken from where its middle
    /// lies in the source, as the colour and "Use Maximum Render Quality"'s filter have it (the first and the last pixel
    /// were the source's outermost ones: the sides of 1920 pixels made 720 lay 0.8 of them too far out, off the colour).
    #[test]
    fn two_by_two_sampling_keeps_the_place() {
        // Brighter by 2 a pixel, across or down.
        for (from, to) in [(96_usize, 36_usize), (96, 64), (48, 108)] {
            for (down, fields) in [(false, false), (true, false), (true, true)] {
                let ramp: Vec<u8> = (0..from * from)
                    .map(|at| if down { at / from } else { at % from })
                    .map(|along| 20 + 2 * along as u8)
                    .collect();
                let mut out = vec![0_u8; to * to];
                let place = (0, 0, to, to);
                super::scale_plane_bilinear_as(&ramp, (from, from), &mut out, to, place, fields)
                    .unwrap();
                // (A field's outermost lines have no line of their own beyond them.)
                for along in 2..to - 2 {
                    let at = (along as f64 + 0.5) * from as f64 / to as f64 - 0.5;
                    let got = out.get(if down { along * to } else { along });
                    let off = got.map_or(0.0, |got| f64::from(*got)) - (20.0 + 2.0 * at);
                    assert!(
                        off.abs() < 0.51,
                        "{from} to {to}, down {down}, fields {fields}: {along} off by {off:.2}"
                    );
                }
            }
        }
    }
}
