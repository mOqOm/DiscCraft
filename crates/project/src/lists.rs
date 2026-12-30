//! Slideshow and playlist document model.

use crate::ids::{AssetId, TimelineId};
use crate::io::ProjectError;
use crate::link::{Link, LinkStreams};
use crate::model::{AssetKind, DiscKind, Project};
use crate::user_ops::UserOp;
use filmcraft_time::{TICKS_PER_SECOND, Tick};
use serde::{Deserialize, Serialize};

/// Default slide duration in seconds.
pub const DEFAULT_SLIDE_SECONDS: u64 = 6;

/// [`DEFAULT_SLIDE_SECONDS`] in ticks.
pub const DEFAULT_SLIDE_DURATION: Tick = Tick(DEFAULT_SLIDE_SECONDS as i64 * 254_016_000_000);

fn default_slide_duration() -> Tick {
    DEFAULT_SLIDE_DURATION
}

/// Default transition length (Encore's 2 seconds).
pub const DEFAULT_TRANSITION_DURATION: Tick = Tick(2 * 254_016_000_000);
/// Shortest transition (0.1 s).
pub const MIN_TRANSITION_DURATION: Tick = Tick(25_401_600_000);
/// Longest transition (10 s).
pub const MAX_TRANSITION_DURATION: Tick = Tick(2_540_160_000_000);

fn default_transition_duration() -> Tick {
    DEFAULT_TRANSITION_DURATION
}

/// `seconds` of timecode at the disc's frame rate, as Encore counts a new slideshow's slide and transition lengths:
/// NTSC's 00;00;06;00 is 180 frames (6.006 s), so three slides make 00;00;18;00.
fn timecode_seconds(settings: &crate::DiscSettings, seconds: u64) -> Tick {
    let per_second: i64 = match settings.standard {
        crate::VideoStandard::Ntsc => 30,
        crate::VideoStandard::Pal => 25,
    };
    let seconds = i64::try_from(seconds).unwrap_or(0);
    settings
        .frame_rate()
        .tick_of(seconds.saturating_mul(per_second))
}

/// The transition between consecutive slides (Encore's slideshow transitions: M6.1283, all seventeen of Encore CS6, as
/// they look at the settings Encore starts them with, docs/encore-behavior.md 9.65).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKind {
    /// A hard cut.
    #[default]
    None,
    /// The next slide fades in over the previous one.
    CrossDissolve,
    /// The previous slide fades to black, then the next fades in.
    DipToBlack,
    /// The next slide wipes in from the left.
    Wipe,
    /// The next slide comes in through a ragged edge that runs from the top left to the bottom right.
    GradientWipe,
    /// The next slide is uncovered by a hand that turns once round the middle, from the left (nine o'clock).
    ClockWipe,
    /// The next slide grows from the top left corner over the previous one.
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
    /// The next slide, stretched wide, shrinks to its width as it fades in.
    StretchIn,
    /// As [`TransitionKind::StretchIn`] (Encore's two look the same).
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

impl TransitionKind {
    /// Every kind, in the order of Encore's list.
    pub const ALL: [TransitionKind; 18] = [
        TransitionKind::None,
        TransitionKind::CrossDissolve,
        TransitionKind::DipToBlack,
        TransitionKind::Wipe,
        TransitionKind::GradientWipe,
        TransitionKind::ClockWipe,
        TransitionKind::Zoom,
        TransitionKind::Push,
        TransitionKind::Slide,
        TransitionKind::PageTurn,
        TransitionKind::CrossStretch,
        TransitionKind::Stretch,
        TransitionKind::StretchIn,
        TransitionKind::StretchOut,
        TransitionKind::StretchOver,
        TransitionKind::CubeSpin,
        TransitionKind::TumbleAway,
        TransitionKind::IrisRound,
    ];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            TransitionKind::None => "none",
            TransitionKind::CrossDissolve => "crossDissolve",
            TransitionKind::DipToBlack => "dipToBlack",
            TransitionKind::Wipe => "wipe",
            TransitionKind::GradientWipe => "gradientWipe",
            TransitionKind::ClockWipe => "clockWipe",
            TransitionKind::Zoom => "zoom",
            TransitionKind::Push => "push",
            TransitionKind::Slide => "slide",
            TransitionKind::PageTurn => "pageTurn",
            TransitionKind::CrossStretch => "crossStretch",
            TransitionKind::Stretch => "stretch",
            TransitionKind::StretchIn => "stretchIn",
            TransitionKind::StretchOut => "stretchOut",
            TransitionKind::StretchOver => "stretchOver",
            TransitionKind::CubeSpin => "cubeSpin",
            TransitionKind::TumbleAway => "tumbleAway",
            TransitionKind::IrisRound => "irisRound",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<TransitionKind> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// Encore's Direction of a transition (M6.1286, docs/encore-behavior.md 9.65): the way it goes across the frame, in the
/// order of Encore's list. Wipe and Slide go every way; the kinds that go one way across or down take a slanting one
/// as across (Cube Spin turns from west to east whatever it is: M6.1351, 9.93); Clock Wipe's hand starts from that side;
/// Page Turn turns from a corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionDirection {
    /// From the top left corner to the bottom right one.
    NorthwestToSoutheast,
    /// From the top down.
    NorthToSouth,
    /// From the top right corner to the bottom left one.
    NortheastToSouthwest,
    /// From the right to the left.
    EastToWest,
    /// From the bottom right corner to the top left one.
    SoutheastToNorthwest,
    /// From the bottom up.
    SouthToNorth,
    /// From the bottom left corner to the top right one.
    SouthwestToNortheast,
    /// From the left to the right (Encore's first setting).
    #[default]
    WestToEast,
}

impl TransitionDirection {
    /// Every direction, in the order of Encore's list.
    pub const ALL: [TransitionDirection; 8] = [
        TransitionDirection::NorthwestToSoutheast,
        TransitionDirection::NorthToSouth,
        TransitionDirection::NortheastToSouthwest,
        TransitionDirection::EastToWest,
        TransitionDirection::SoutheastToNorthwest,
        TransitionDirection::SouthToNorth,
        TransitionDirection::SouthwestToNortheast,
        TransitionDirection::WestToEast,
    ];

    /// The name in command parameters.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TransitionDirection::NorthwestToSoutheast => "northwestToSoutheast",
            TransitionDirection::NorthToSouth => "northToSouth",
            TransitionDirection::NortheastToSouthwest => "northeastToSouthwest",
            TransitionDirection::EastToWest => "eastToWest",
            TransitionDirection::SoutheastToNorthwest => "southeastToNorthwest",
            TransitionDirection::SouthToNorth => "southToNorth",
            TransitionDirection::SouthwestToNortheast => "southwestToNortheast",
            TransitionDirection::WestToEast => "westToEast",
        }
    }

    /// Parses a command parameter.
    #[must_use]
    pub fn parse(text: &str) -> Option<TransitionDirection> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.as_str() == text)
    }
}

/// Encore's Anti-Aliasing of a transition's edges (M6.1286): how soft they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionAntiAliasing {
    /// Hard edges (Encore's first setting).
    #[default]
    Off,
    /// A little soft.
    Low,
    /// Softer.
    Medium,
    /// The softest.
    High,
}

impl TransitionAntiAliasing {
    /// Every setting, in the order of Encore's list.
    pub const ALL: [TransitionAntiAliasing; 4] = [
        TransitionAntiAliasing::Off,
        TransitionAntiAliasing::Low,
        TransitionAntiAliasing::Medium,
        TransitionAntiAliasing::High,
    ];

    /// The name in command parameters.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TransitionAntiAliasing::Off => "off",
            TransitionAntiAliasing::Low => "low",
            TransitionAntiAliasing::Medium => "medium",
            TransitionAntiAliasing::High => "high",
        }
    }

    /// Parses a command parameter.
    #[must_use]
    pub fn parse(text: &str) -> Option<TransitionAntiAliasing> {
        Self::ALL.into_iter().find(|level| level.as_str() == text)
    }
}

/// Encore's options of a transition (M6.1286, docs/encore-behavior.md 9.65): its Direction, Reverse, Border Width and
/// Border Color, Anti-Aliasing and Position, each used by the kinds whose tab shows it. As in Encore, a slide keeps one
/// set whatever its kind (also while it matches the show's), and the show has its own for its transition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionOptions {
    /// Which way it goes.
    #[serde(default, skip_serializing_if = "is_west_to_east")]
    pub direction: TransitionDirection,
    /// Played backwards, the slides' parts swapped (the slide going out leaves as the forward one's slide coming in
    /// comes).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    /// The width of the band drawn along its edges, in pixels of the frame (0: none).
    #[serde(default, skip_serializing_if = "is_zero_width")]
    pub border_width: u32,
    /// The band's colour.
    #[serde(default, skip_serializing_if = "is_black")]
    pub border_color: [u8; 3],
    /// How soft its edges are.
    #[serde(default, skip_serializing_if = "is_no_anti_aliasing")]
    pub anti_aliasing: TransitionAntiAliasing,
    /// Where Zoom and Iris Round grow from, in pixels of the frame from its top left corner (Encore takes any, also
    /// outside the frame).
    #[serde(default, skip_serializing_if = "is_origin")]
    pub position: [u32; 2],
}

impl TransitionOptions {
    /// Whether these are Encore's first settings.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == TransitionOptions::default()
    }
}

fn is_west_to_east(direction: &TransitionDirection) -> bool {
    *direction == TransitionDirection::WestToEast
}

fn is_zero_width(width: &u32) -> bool {
    *width == 0
}

fn is_black(color: &[u8; 3]) -> bool {
    *color == [0, 0, 0]
}

fn is_no_anti_aliasing(level: &TransitionAntiAliasing) -> bool {
    *level == TransitionAntiAliasing::Off
}

fn is_origin(position: &[u32; 2]) -> bool {
    *position == [0, 0]
}

/// Minimum slide duration (0.5 s).
pub const MIN_SLIDE_DURATION: Tick = Tick(127_008_000_000);

/// Maximum slide duration (1 h).
pub const MAX_SLIDE_DURATION: Tick = Tick(914_457_600_000_000);

/// The shortest a slide of a show fitted to its sounds is shown (M6.1048: three pictures. One shown for less than a picture
/// left two chapters in one group of pictures, and the build stopped).
pub const SHORTEST_FITTED: Tick = Tick(TICKS_PER_SECOND / 10);

/// Maximum slides in one slideshow. (M6.1048: 99 before, the chapters of a DVD title. Encore CS6 takes more, and puts the
/// slides past the last chapter there may be in that chapter: [`Project::most_chapters`].)
pub const MAX_SLIDES: usize = 2_000;

/// The most sounds of a slideshow. (M6.1573: 99 before. Encore CS6 takes 105 chosen for a new one without a word, and shows
/// no limit. Only adding one is held to it: a project with more is opened, by alpha.30 too.)
pub const MAX_SOUNDS: usize = 999;

/// Maximum items in one playlist.
const MAX_PLAYLIST_ITEMS: usize = 99;

/// How a slide's picture fills the frame (Encore's slide "Scale").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlideScale {
    /// Scaled to fit, the rest black.
    #[default]
    ScaleAndMatte,
    /// Scaled to cover the frame, the overflow cut off.
    ScaleAndCrop,
    /// Pixel for pixel, centred.
    NoScale,
}

impl SlideScale {
    /// Every choice, in Encore's order.
    pub const ALL: [SlideScale; 3] = [
        SlideScale::ScaleAndMatte,
        SlideScale::ScaleAndCrop,
        SlideScale::NoScale,
    ];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            SlideScale::ScaleAndMatte => "scaleAndMatte",
            SlideScale::ScaleAndCrop => "scaleAndCrop",
            SlideScale::NoScale => "noScale",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<SlideScale> {
        Self::ALL.into_iter().find(|scale| scale.as_str() == text)
    }
}

/// Which way a slide's picture travels while it is up (Encore's slide effect "Pan"). M6.1273: Encore's sixteen pans,
/// named by where the frame goes over the picture; the first four (from M6.235) by the way the picture moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlidePan {
    /// The picture stays where it is.
    #[default]
    None,
    /// The picture moves to the left: the frame goes from the west edge to the east (Encore's "West to East").
    Left,
    /// The picture moves to the right: east to west.
    Right,
    /// The picture moves up: north to south.
    Up,
    /// The picture moves down: south to north.
    Down,
    /// From the northwest corner to the southeast.
    NorthwestToSoutheast,
    /// From the northeast corner to the southwest.
    NortheastToSouthwest,
    /// From the southeast corner to the northwest.
    SoutheastToNorthwest,
    /// From the southwest corner to the northeast.
    SouthwestToNortheast,
    /// From the north edge to the middle.
    NorthToCenter,
    /// From the east edge to the middle.
    EastToCenter,
    /// From the south edge to the middle.
    SouthToCenter,
    /// From the west edge to the middle.
    WestToCenter,
    /// From the northwest corner to the middle.
    NorthwestToCenter,
    /// From the northeast corner to the middle.
    NortheastToCenter,
    /// From the southeast corner to the middle.
    SoutheastToCenter,
    /// From the southwest corner to the middle.
    SouthwestToCenter,
}

impl SlidePan {
    /// Every choice, in the order of Encore's list.
    pub const ALL: [SlidePan; 17] = [
        SlidePan::None,
        SlidePan::Up,
        SlidePan::Right,
        SlidePan::Down,
        SlidePan::Left,
        SlidePan::NorthwestToSoutheast,
        SlidePan::NortheastToSouthwest,
        SlidePan::SoutheastToNorthwest,
        SlidePan::SouthwestToNortheast,
        SlidePan::NorthToCenter,
        SlidePan::EastToCenter,
        SlidePan::SouthToCenter,
        SlidePan::WestToCenter,
        SlidePan::NorthwestToCenter,
        SlidePan::NortheastToCenter,
        SlidePan::SoutheastToCenter,
        SlidePan::SouthwestToCenter,
    ];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            SlidePan::None => "none",
            SlidePan::Left => "left",
            SlidePan::Right => "right",
            SlidePan::Up => "up",
            SlidePan::Down => "down",
            SlidePan::NorthwestToSoutheast => "northwestToSoutheast",
            SlidePan::NortheastToSouthwest => "northeastToSouthwest",
            SlidePan::SoutheastToNorthwest => "southeastToNorthwest",
            SlidePan::SouthwestToNortheast => "southwestToNortheast",
            SlidePan::NorthToCenter => "northToCenter",
            SlidePan::EastToCenter => "eastToCenter",
            SlidePan::SouthToCenter => "southToCenter",
            SlidePan::WestToCenter => "westToCenter",
            SlidePan::NorthwestToCenter => "northwestToCenter",
            SlidePan::NortheastToCenter => "northeastToCenter",
            SlidePan::SoutheastToCenter => "southeastToCenter",
            SlidePan::SouthwestToCenter => "southwestToCenter",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<SlidePan> {
        Self::ALL.into_iter().find(|pan| pan.as_str() == text)
    }

    /// Where the frame is on the picture at the start and at the end: -1, 0 or 1 across (west edge, middle, east
    /// edge) and down (north, middle, south). `None` stays in the middle.
    #[must_use]
    pub fn ends(self) -> ((i8, i8), (i8, i8)) {
        match self {
            SlidePan::None => ((0, 0), (0, 0)),
            SlidePan::Left => ((-1, 0), (1, 0)),
            SlidePan::Right => ((1, 0), (-1, 0)),
            SlidePan::Up => ((0, -1), (0, 1)),
            SlidePan::Down => ((0, 1), (0, -1)),
            SlidePan::NorthwestToSoutheast => ((-1, -1), (1, 1)),
            SlidePan::NortheastToSouthwest => ((1, -1), (-1, 1)),
            SlidePan::SoutheastToNorthwest => ((1, 1), (-1, -1)),
            SlidePan::SouthwestToNortheast => ((-1, 1), (1, -1)),
            SlidePan::NorthToCenter => ((0, -1), (0, 0)),
            SlidePan::EastToCenter => ((1, 0), (0, 0)),
            SlidePan::SouthToCenter => ((0, 1), (0, 0)),
            SlidePan::WestToCenter => ((-1, 0), (0, 0)),
            SlidePan::NorthwestToCenter => ((-1, -1), (0, 0)),
            SlidePan::NortheastToCenter => ((1, -1), (0, 0)),
            SlidePan::SoutheastToCenter => ((1, 1), (0, 0)),
            SlidePan::SouthwestToCenter => ((-1, 1), (0, 0)),
        }
    }

    /// M6.1273: whether a project of schema 1 (0.1.0-alpha.29) knows it (the pans from M6.235).
    pub(crate) fn first_four(self) -> bool {
        matches!(
            self,
            SlidePan::None | SlidePan::Left | SlidePan::Right | SlidePan::Up | SlidePan::Down
        )
    }
}

/// How a slide's picture is scaled while it is up (Encore's slide effect "Zoom").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlideZoom {
    /// The picture grows (Encore's default).
    #[default]
    In,
    /// The picture shrinks back to its size.
    Out,
    /// The picture keeps its size.
    None,
}

impl SlideZoom {
    /// Every choice.
    pub const ALL: [SlideZoom; 3] = [SlideZoom::In, SlideZoom::Out, SlideZoom::None];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            SlideZoom::In => "in",
            SlideZoom::Out => "out",
            SlideZoom::None => "none",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<SlideZoom> {
        Self::ALL.into_iter().find(|zoom| zoom.as_str() == text)
    }
}

/// A slide's pan and zoom (Encore's slide "Effects": Pan & Zoom).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideEffect {
    /// Which way the picture travels.
    #[serde(default)]
    pub pan: SlidePan,
    /// How the picture is scaled.
    #[serde(default)]
    pub zoom: SlideZoom,
}

impl SlideEffect {
    /// A random pan and zoom, as Encore's "Random Pan & Zoom" writes into a slide: one of Encore's sixteen pans that move
    /// (M6.1276: Encore never picked None in 45 picks, docs/encore-behavior.md 9.7) with a zoom in, a zoom out or none,
    /// each about as often (15, 13 and 17 of those 45). The same `seed` gives the same pick. Until M6.1276 a build gave a
    /// slide without its own effect the pick of its place in the show (`seed` = its index): a project of schema 1 gets
    /// those picks written into its slides when it is read (`Project::write_random_pan_zoom`).
    #[must_use]
    pub fn random(seed: u64) -> SlideEffect {
        // A small integer hash of the seed (multiply and fold), enough to spread the choices.
        let mixed = seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let folded = (mixed >> 32) ^ (mixed & 0xFFFF_FFFF);
        // The pans that move (all but None, the first).
        let all: &'static [SlidePan] = &SlidePan::ALL;
        let pans = all.get(1..).unwrap_or_default();
        let count = pans.len().max(1) as u64;
        let pan = usize::try_from(folded % count)
            .ok()
            .and_then(|at| pans.get(at).copied())
            .unwrap_or(SlidePan::Left);
        let zoom = match (folded / count) % 3 {
            0 => SlideZoom::In,
            1 => SlideZoom::Out,
            _ => SlideZoom::None,
        };
        SlideEffect { pan, zoom }
    }
}

/// The outline of a slide's subtitle (Encore's Stroke).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SlideStroke {
    /// No outline.
    None,
    /// A thin outline.
    Thin,
    /// A medium outline (Encore's default).
    #[default]
    Medium,
    /// A thick outline.
    Thick,
    /// The thickest outline (Encore's 極太).
    ExtraThick,
}

impl SlideStroke {
    /// Every choice, thinnest first.
    pub const ALL: [SlideStroke; 5] = [
        SlideStroke::None,
        SlideStroke::Thin,
        SlideStroke::Medium,
        SlideStroke::Thick,
        SlideStroke::ExtraThick,
    ];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            SlideStroke::None => "none",
            SlideStroke::Thin => "thin",
            SlideStroke::Medium => "medium",
            SlideStroke::Thick => "thick",
            SlideStroke::ExtraThick => "extraThick",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<SlideStroke> {
        Self::ALL.into_iter().find(|stroke| stroke.as_str() == text)
    }

    /// The outline's width in pixels.
    pub fn pixels(self) -> u8 {
        match self {
            SlideStroke::None => 0,
            SlideStroke::Thin => 1,
            SlideStroke::Medium => 2,
            SlideStroke::Thick => 3,
            SlideStroke::ExtraThick => 4,
        }
    }
}

fn is_default_stroke(stroke: &SlideStroke) -> bool {
    *stroke == SlideStroke::Medium
}

fn is_first_group(group: &u8) -> bool {
    *group == 0
}

/// What a slide's subtitle alignment is read as when the file has none: the bottom, which the versions before M6.1630
/// gave every new slide and so never wrote (a project saved by them keeps its subtitles where they were).
fn bottom_aligned() -> u8 {
    100
}

/// M6.1630: a new slide's subtitle alignment, the middle (docs/encore-behavior.md 9.148: Encore's, whatever was used
/// before, in a new project and after Encore is started again). It was the bottom (100).
const NEW_SLIDE_ALIGN: u8 = 50;

fn is_bottom_aligned(percent: &u8) -> bool {
    *percent == 100
}

fn is_default_scale(scale: &SlideScale) -> bool {
    *scale == SlideScale::ScaleAndMatte
}

/// A slide's own transition (Encore's per-slide Transition tab), replacing the show's for the cut out of it (M6.1283: as
/// Encore's; the last slide's is kept but plays nowhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTransition {
    /// Which transition.
    pub kind: TransitionKind,
    /// Its length, centred on the cut.
    pub duration: Tick,
}

impl Slideshow {
    /// Which slides stay up until the viewer moves on: all of them with the show's Manual Advance, else the
    /// slides that have their own. M6.1048: the slides of a longer show than a title may have chapters (`most`:
    /// [`Project::most_chapters`]) play on from the last chapter's first one to the show's last one, as Encore's do (its
    /// help: "you cannot use Manual Advance on your remote for individual slides in the last chapter").
    #[must_use]
    pub fn held_slides(&self, most: usize) -> Vec<bool> {
        let last = self.slides.len().saturating_sub(1);
        self.slides
            .iter()
            .enumerate()
            .map(|(index, slide)| {
                let own_chapter = index.saturating_add(1) < most || index == last;
                own_chapter && (self.manual_advance || slide.manual_advance)
            })
            .collect()
    }

    /// [`Slideshow::held_slides`] by chapter: whether each chapter's last slide stays up.
    #[must_use]
    pub fn held_chapters(&self, most: usize) -> Vec<bool> {
        let mut held = self.held_slides(most);
        if held.len() > most
            && let Some(last) = held.pop()
        {
            held.truncate(most.saturating_sub(1));
            held.push(last);
        }
        held
    }

    /// The pan and zoom the slide at `index` plays with: its own. (M6.1276: Random Pan & Zoom writes its picks into the
    /// slides, as Encore's; a build no longer adds them.)
    #[must_use]
    pub fn slide_effect(&self, index: usize) -> Option<SlideEffect> {
        self.slides.get(index)?.effect
    }

    /// M6.1276: the random pan and zoom Random Pan & Zoom writes into the slide at `index` of this show, from `seed`
    /// (one for each time it is turned on): a pick of its own for each show and each place.
    #[must_use]
    pub fn random_effect(&self, seed: u64, index: usize) -> SlideEffect {
        let place = (index as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        let show = self.id.wrapping_mul(0xA076_1D64_78BD_642F);
        SlideEffect::random(seed.rotate_left(17) ^ place ^ show)
    }

    /// The lengths the slides are shown for when the show's sounds together last `sound` seconds (`None` when that is not
    /// known): their own, or with "Fit Slideshow to Audio Duration" equal ones that end with the sound. M6.1047: the
    /// slides' own lengths do not count then, as Encore has it (its help: "adjusts the length of each slide in the slide
    /// show equally ... overrides the individual slide duration settings"); they were stretched in proportion.
    #[must_use]
    pub fn lengths_shown(&self, sound: Option<f64>) -> Vec<Tick> {
        let each = sound
            .filter(|seconds| self.fit_to_audio && seconds.is_finite() && *seconds > 0.0)
            // `as` saturates. (A show has at most some thousands of slides.)
            .map(|seconds| seconds * TICKS_PER_SECOND as f64 / self.slides.len().max(1) as f64)
            .map(|ticks| Tick(ticks.round() as i64).max(SHORTEST_FITTED));
        self.slides
            .iter()
            .map(|slide| each.unwrap_or(slide.duration))
            .collect()
    }

    /// Whether the slides have lengths of their own that differ from each other.
    #[must_use]
    pub fn lengths_differ(&self) -> bool {
        let mut lengths = self.slides.iter().map(|slide| slide.duration);
        let first = lengths.next();
        lengths.any(|length| Some(length) != first)
    }

    /// The audio clips in playing order (the single `audio` of an older file counts as one clip).
    pub fn audio_list(&self) -> Vec<AssetId> {
        if self.audio_clips.is_empty() {
            self.audio.into_iter().collect()
        } else {
            self.audio_clips.clone()
        }
    }
}

/// One still image slide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slide {
    /// Image asset.
    pub asset: AssetId,
    /// Display duration.
    pub duration: Tick,
    /// How the picture fills the frame.
    #[serde(default, skip_serializing_if = "is_default_scale")]
    pub scale: SlideScale,
    /// The transition out of this slide when it differs from the show's (M6.1283: as Encore's; on the last slide it is
    /// kept, as Encore keeps it greyed, but plays nowhere).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<SlideTransition>,
    /// The transition into this slide, as files from before M6.1283 had it (`transition`): read only, and moved onto
    /// the slide before as its [`Slide::transition_out`] when the file is read ([`Project::move_slide_transitions_out`]).
    #[serde(default, rename = "transition", skip_serializing)]
    pub(crate) transition_into: Option<SlideTransition>,
    /// M6.1286: the options of the slide's transition (Encore's Direction, Reverse, Border, Anti-Aliasing, Position),
    /// kept while it matches the show's and when its kind changes, as Encore keeps them; the show's own are used where
    /// it matches.
    #[serde(default, skip_serializing_if = "TransitionOptions::is_default")]
    pub transition_options: TransitionOptions,
    /// Encore's "Create Subtitle": the slide's name is shown as a subtitle while the slide is up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subtitle: bool,
    /// The slide's own name; empty means the picture's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The slide's description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Encore's "Include: Name" turned off: the subtitle leaves the name out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subtitle_without_name: bool,
    /// Encore's "Include: Description": the subtitle shows the description.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subtitle_description: bool,
    /// Encore's Stroke of the subtitle: the outline around its letters.
    #[serde(default, skip_serializing_if = "is_default_stroke")]
    pub subtitle_stroke: SlideStroke,
    /// Encore's Alignment of the subtitle: where it sits from the top (0) to the bottom (100), in percent. A new slide's
    /// is 50 (M6.1630); a file without it is read as 100 ([`bottom_aligned`]).
    #[serde(default = "bottom_aligned", skip_serializing_if = "is_bottom_aligned")]
    pub subtitle_align: u8,
    /// Encore's Highlight of the subtitle: the colour group (from 0) it uses.
    #[serde(default, skip_serializing_if = "is_first_group")]
    pub subtitle_group: u8,
    /// Encore's "Pan & Zoom" on the slide: the picture moves while the slide is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<SlideEffect>,
    /// M6.1280: the pan and zoom kept while the slide's Pan & Zoom is off, as Encore keeps them (greyed) and gives them
    /// back when it is turned on again. `None` while it is on, and when they are the default ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_effect: Option<SlideEffect>,
    /// Encore's "Manual Advance" on the slide: it stays up until the viewer moves on (the show's own Manual
    /// Advance holds every slide).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_advance: bool,
}

impl Slide {
    /// The slide's pan and zoom values: those it plays with while its Pan & Zoom is on, else those kept for it
    /// (M6.1280: Encore greys them while it is off).
    #[must_use]
    pub fn pan_zoom(&self) -> SlideEffect {
        self.effect.or(self.kept_effect).unwrap_or_default()
    }

    /// Turns the slide's Pan & Zoom on or off with the values `values` (kept while it is off).
    pub fn set_pan_zoom(&mut self, on: bool, values: SlideEffect) {
        if on {
            self.effect = Some(values);
            self.kept_effect = None;
        } else {
            self.effect = None;
            self.kept_effect = Some(values).filter(|values| *values != SlideEffect::default());
        }
    }

    /// M6.1280: what Encore's Copy Attributes takes from the slide: its transition (M6.1286: with its options) and its Pan
    /// & Zoom (on or off, with the values).
    #[must_use]
    pub fn attributes(&self) -> SlideAttributes {
        SlideAttributes {
            transition: self.transition_out,
            options: self.transition_options,
            pan_zoom: self.effect.is_some(),
            values: self.pan_zoom(),
        }
    }

    /// Whether Encore's Copy Attributes can take the slide's: it has a transition of its own or its Pan & Zoom on
    /// (M6.1280: Encore greys Copy Attributes on a slide with neither; values kept while it is off do not count).
    #[must_use]
    pub fn has_attributes(&self) -> bool {
        self.transition_out.is_some() || self.effect.is_some()
    }
}

/// M6.1280: a slide's attributes as Encore's Copy Attributes takes them and Paste Attributes gives them to other slides:
/// the transition (`None`: the show's, Encore's "Match Slideshow") and the Pan & Zoom with its values. Not the length,
/// the scale, the name, the subtitle or Manual Advance (Encore copies none of those).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlideAttributes {
    /// The slide's own transition, or `None` for the show's.
    pub transition: Option<SlideTransition>,
    /// M6.1286: the options of its transition (Encore pastes them all; its colour came out wrong, which DiscCraft does
    /// not copy: docs/encore-behavior.md 10).
    pub options: TransitionOptions,
    /// Whether its Pan & Zoom is on.
    pub pan_zoom: bool,
    /// Its pan and zoom values (also those kept while it is off).
    pub values: SlideEffect,
}

/// Slideshow document object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slideshow {
    /// Shared object id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// Slides.
    #[serde(default)]
    pub slides: Vec<Slide>,
    /// Optional audio asset (the first clip; kept for older files).
    #[serde(default)]
    pub audio: Option<AssetId>,
    /// Audio clips played one after another (Encore's audio list). When empty, `audio` alone plays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_clips: Vec<AssetId>,
    /// Encore's "Loop Audio": the clips start over until the show ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loop_audio: bool,
    /// Encore's "Fit Slideshow to Audio Duration": the slides stretch (or shrink) so the show lasts as long as
    /// the audio.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fit_to_audio: bool,
    /// The show's own colour set for its slides' subtitles (`None`: the default set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_colors: Option<crate::SubtitleColorSet>,
    /// The project's named subtitle colour set the show is on (M6.1382, as a timeline's
    /// [`crate::Timeline::subtitle_color_set_name`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_color_set_name: Option<String>,
    /// Action at slideshow end.
    #[serde(default)]
    pub end_action: Link,
    /// The audio and subtitle the end action selects before it jumps (Encore's Specify Link, M6.1256).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub end_action_streams: LinkStreams,
    /// Where to go when the title the end action plays is over (Encore's Override, M6.873).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_link: Option<Link>,
    /// The audio and subtitle the override selects before it jumps (M6.1256).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub override_streams: LinkStreams,
    /// Where the remote's Menu key goes while the slideshow plays from a DVD (M6.873; the last menu, as a new
    /// timeline's, unless it is set). On a Blu-ray, the menu its Pop-up Menu key opens, when this is a pop-up menu
    /// (M6.942, `Project::slideshow_popup`).
    #[serde(default = "last_menu", skip_serializing_if = "is_last_menu")]
    pub menu_remote: Link,
    /// The audio and subtitle the menu remote selects before it jumps (Encore's Specify Link, M6.1262; DVD).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub menu_remote_streams: LinkStreams,
    /// Remote operations prohibited while the slideshow plays, besides the disc's (M6.873).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prohibited_ops: Vec<UserOp>,
    /// The title's own parental level (M6.363): `None` the disc's, `Some(0)` none, `Some(1..=8)` that level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parental_level: Option<u8>,
    /// Free description (kept in the project only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The slideshow's slide duration (Encore's "Slide Duration"): new slides get it, and slides that match it
    /// follow when it changes.
    #[serde(default = "default_slide_duration")]
    pub slide_duration: Tick,
    /// The transition at every cut (Encore's "Default Transition").
    #[serde(default, skip_serializing_if = "is_no_transition")]
    pub transition: TransitionKind,
    /// The transition's length, centred on the cut.
    #[serde(default = "default_transition_duration")]
    pub transition_duration: Tick,
    /// M6.1286: the options of the show's transition (Encore's slideshow Transition tab has them too), used at the cuts
    /// out of the slides that match it.
    #[serde(default, skip_serializing_if = "TransitionOptions::is_default")]
    pub transition_options: TransitionOptions,
    /// Encore's "Manual Advance": every slide holds until the viewer presses Next (or Enter). On a DVD each
    /// slide's cell gets an infinite still time; the slide durations then only set how long the picture plays
    /// before it holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_advance: bool,
    /// Encore's "Random Pan & Zoom". M6.1276: as in Encore, turning it on writes a random pan and zoom into every slide
    /// (and a slide added while it is on gets one), turning it off turns every slide's off; the slides play their own.
    /// In a file of schema 1 it meant that a build gave each slide without an effect of its own one
    /// (`Project::write_random_pan_zoom`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_pan_zoom: bool,
}

fn last_menu() -> Link {
    Link::LastMenu
}

fn is_last_menu(link: &Link) -> bool {
    *link == Link::LastMenu
}

fn is_no_transition(kind: &TransitionKind) -> bool {
    *kind == TransitionKind::None
}

/// One playlist item: a timeline, a slideshow or a chapter playlist (Encore's playlists hold all three), and since
/// M6.1274 a chapter of a timeline or an entry of a chapter playlist, which plays from there (Encore's Specify Link of
/// a playlist's item takes them: "c:Chapter 3", "c Chapter Playlist:Chapter 2"; docs/encore-behavior.md 9.55). In the
/// project file a timeline is a bare id (the only kind older files have); the others are `{"slideshow": id}` /
/// `{"chapterPlaylist": id}`, a chapter `{"timeline": id, "chapter": n}` and an entry `{"chapterPlaylist": id,
/// "entry": n}` (both zero-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PlaylistItemRepr", into = "PlaylistItemRepr")]
pub enum PlaylistItem {
    /// A timeline, played from its start.
    Timeline(TimelineId),
    /// A slideshow.
    Slideshow(u64),
    /// A chapter playlist.
    ChapterPlaylist(u64),
    /// A timeline from one of its chapters (M6.1274), as a link to it plays it; the first chapter is
    /// [`PlaylistItem::Timeline`] ([`PlaylistItem::timeline_chapter`] makes it so).
    TimelineChapter {
        /// The timeline.
        id: TimelineId,
        /// The chapter it plays from (zero-based, an index into the timeline's chapters). It follows its chapter when
        /// the chapters change; the item goes with it.
        chapter: u32,
    },
    /// A chapter playlist from one of its entries to its end (M6.1274), as a link to the entry plays it (a random or
    /// shuffled list plays from its start).
    ChapterPlaylistEntry {
        /// The chapter playlist.
        id: u64,
        /// The entry it plays from (zero-based, an index into the list's entries). It follows its entry when the list
        /// changes; the item goes with it.
        entry: u32,
    },
}

impl PlaylistItem {
    /// Timeline `id` from chapter `chapter` (zero-based): the whole timeline for its first chapter.
    #[must_use]
    pub fn timeline_chapter(id: TimelineId, chapter: u32) -> Self {
        if chapter == 0 {
            PlaylistItem::Timeline(id)
        } else {
            PlaylistItem::TimelineChapter { id, chapter }
        }
    }

    /// The item's object id.
    pub fn id(self) -> u64 {
        match self {
            PlaylistItem::Timeline(id) | PlaylistItem::TimelineChapter { id, .. } => id.0,
            PlaylistItem::Slideshow(id)
            | PlaylistItem::ChapterPlaylist(id)
            | PlaylistItem::ChapterPlaylistEntry { id, .. } => id,
        }
    }

    /// The title the item plays (M6.1274): the whole timeline or chapter playlist for a chapter or an entry.
    #[must_use]
    pub fn title(self) -> Self {
        match self {
            PlaylistItem::TimelineChapter { id, .. } => PlaylistItem::Timeline(id),
            PlaylistItem::ChapterPlaylistEntry { id, .. } => PlaylistItem::ChapterPlaylist(id),
            whole => whole,
        }
    }

    /// The timeline the item plays, from its start or from a chapter.
    #[must_use]
    pub fn timeline(self) -> Option<TimelineId> {
        match self {
            PlaylistItem::Timeline(id) | PlaylistItem::TimelineChapter { id, .. } => Some(id),
            _ => None,
        }
    }

    /// The chapter playlist the item plays, whole or from an entry.
    #[must_use]
    pub fn chapter_playlist(self) -> Option<u64> {
        match self {
            PlaylistItem::ChapterPlaylist(id) | PlaylistItem::ChapterPlaylistEntry { id, .. } => {
                Some(id)
            }
            _ => None,
        }
    }

    /// The link that plays this item.
    pub fn link(self) -> Link {
        match self {
            PlaylistItem::Timeline(id) => Link::Timeline { id, chapter: 0 },
            PlaylistItem::Slideshow(id) => Link::Slideshow { id },
            PlaylistItem::ChapterPlaylist(id) => Link::chapter_playlist(id),
            PlaylistItem::TimelineChapter { id, chapter } => Link::Timeline { id, chapter },
            PlaylistItem::ChapterPlaylistEntry { id, entry } => Link::ChapterPlaylist {
                id,
                entry: Some(entry),
            },
        }
    }

    /// The item a link names, if the link plays a title: a chapter link plays its timeline from that chapter, a link to
    /// an entry its chapter playlist from that entry (M6.1274; before, both played the title from its start).
    pub fn from_link(link: &Link) -> Option<Self> {
        match link {
            Link::Timeline { id, chapter } => Some(PlaylistItem::timeline_chapter(*id, *chapter)),
            Link::Slideshow { id } => Some(PlaylistItem::Slideshow(*id)),
            Link::ChapterPlaylist { id, entry: None } => Some(PlaylistItem::ChapterPlaylist(*id)),
            Link::ChapterPlaylist {
                id,
                entry: Some(entry),
            } => Some(PlaylistItem::ChapterPlaylistEntry {
                id: *id,
                entry: *entry,
            }),
            Link::NotSet
            | Link::Stop
            | Link::LastMenu
            | Link::Resume
            | Link::Menu { .. }
            | Link::Playlist { .. } => None,
        }
    }

    /// Whether the item's object exists in `project`, with the chapter or the entry it plays from.
    pub fn exists_in(self, project: &Project) -> bool {
        self.missing_in(project).is_none()
    }

    /// What of the item `project` does not have (M6.1274: the object, or its chapter or entry), for the project's
    /// check; `None` when it has it all.
    #[must_use]
    pub fn missing_in(self, project: &Project) -> Option<String> {
        let within = |index: u32, count: usize| usize::try_from(index).is_ok_and(|at| at < count);
        match self {
            PlaylistItem::Timeline(id) => {
                (!project.timelines.contains_key(&id)).then(|| format!("timeline {}", id.0))
            }
            PlaylistItem::Slideshow(id) => {
                (!project.slideshows.contains_key(&id)).then(|| format!("slideshow {id}"))
            }
            PlaylistItem::ChapterPlaylist(id) => (!project.chapter_playlists.contains_key(&id))
                .then(|| format!("chapter playlist {id}")),
            PlaylistItem::TimelineChapter { id, chapter } => match project.timelines.get(&id) {
                None => Some(format!("timeline {}", id.0)),
                Some(found) => (!within(chapter, found.chapters.len()))
                    .then(|| format!("chapter {chapter} of timeline {}", id.0)),
            },
            PlaylistItem::ChapterPlaylistEntry { id, entry } => {
                match project.chapter_playlists.get(&id) {
                    None => Some(format!("chapter playlist {id}")),
                    Some(found) => (!within(entry, found.chapters.len()))
                        .then(|| format!("entry {entry} of chapter playlist {id}")),
                }
            }
        }
    }

    /// The display name of the item's object in `project` (the timeline's or the list's for a chapter or an entry).
    pub fn name_in(self, project: &Project) -> Option<String> {
        if let Some(id) = self.timeline() {
            return project.timelines.get(&id).map(|t| t.name.clone());
        }
        if let Some(id) = self.chapter_playlist() {
            return project.chapter_playlists.get(&id).map(|c| c.name.clone());
        }
        project.slideshows.get(&self.id()).map(|s| s.name.clone())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PlaylistItemRepr {
    Timeline(u64),
    Object(PlaylistItemObject),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistItemObject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timeline: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slideshow: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chapter_playlist: Option<u64>,
    /// M6.1274: the chapter a timeline's item plays from (zero-based; none is its start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chapter: Option<u32>,
    /// M6.1274: the entry a chapter playlist's item plays from (zero-based; none is the whole list).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entry: Option<u32>,
}

impl From<PlaylistItemRepr> for PlaylistItem {
    fn from(repr: PlaylistItemRepr) -> Self {
        match repr {
            PlaylistItemRepr::Timeline(id) => PlaylistItem::Timeline(TimelineId(id)),
            PlaylistItemRepr::Object(object) => {
                if let Some(id) = object.slideshow {
                    PlaylistItem::Slideshow(id)
                } else if let Some(id) = object.chapter_playlist {
                    match object.entry {
                        Some(entry) => PlaylistItem::ChapterPlaylistEntry { id, entry },
                        None => PlaylistItem::ChapterPlaylist(id),
                    }
                } else {
                    // An unknown object names no timeline; the project check reports it as missing.
                    PlaylistItem::timeline_chapter(
                        TimelineId(object.timeline.unwrap_or(0)),
                        object.chapter.unwrap_or(0),
                    )
                }
            }
        }
    }
}

impl From<PlaylistItem> for PlaylistItemRepr {
    fn from(item: PlaylistItem) -> Self {
        match item {
            // (A timeline's first chapter is its bare id, as an older file has it.)
            PlaylistItem::Timeline(id) | PlaylistItem::TimelineChapter { id, chapter: 0 } => {
                PlaylistItemRepr::Timeline(id.0)
            }
            PlaylistItem::Slideshow(id) => PlaylistItemRepr::Object(PlaylistItemObject {
                slideshow: Some(id),
                ..PlaylistItemObject::default()
            }),
            PlaylistItem::ChapterPlaylist(id) => PlaylistItemRepr::Object(PlaylistItemObject {
                chapter_playlist: Some(id),
                ..PlaylistItemObject::default()
            }),
            PlaylistItem::TimelineChapter { id, chapter } => {
                PlaylistItemRepr::Object(PlaylistItemObject {
                    timeline: Some(id.0),
                    chapter: Some(chapter),
                    ..PlaylistItemObject::default()
                })
            }
            PlaylistItem::ChapterPlaylistEntry { id, entry } => {
                PlaylistItemRepr::Object(PlaylistItemObject {
                    chapter_playlist: Some(id),
                    entry: Some(entry),
                    ..PlaylistItemObject::default()
                })
            }
        }
    }
}

/// Playlist document object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    /// Shared object id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// Items in play order.
    #[serde(default)]
    pub items: Vec<PlaylistItem>,
    /// The audio and subtitle each item selects before it plays (Encore's Specify Link of a playlist's item, M6.1262),
    /// by the item's place in `items`; an item past the end of this list selects nothing. The project's methods keep
    /// it beside the items ([`Playlist::item_streams_of`]); written only when an item selects something.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_streams: Vec<LinkStreams>,
    /// Action at playlist end.
    #[serde(default)]
    pub end_action: Link,
    /// The audio and subtitle the end action selects before it jumps (Encore's Specify Link, M6.1256).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub end_action_streams: LinkStreams,
}

impl Playlist {
    /// The audio and subtitle item `index` selects before it plays (M6.1262); no change for an item without them.
    #[must_use]
    pub fn item_streams_of(&self, index: usize) -> LinkStreams {
        if index >= self.items.len() {
            return LinkStreams::default();
        }
        self.item_streams.get(index).copied().unwrap_or_default()
    }

    /// Sets the audio and subtitle item `index` selects (nothing happens past the items).
    pub fn set_item_streams(&mut self, index: usize, streams: LinkStreams) {
        if index >= self.items.len() {
            return;
        }
        self.pad_item_streams();
        if let Some(slot) = self.item_streams.get_mut(index) {
            *slot = streams;
        }
        self.trim_item_streams();
    }

    /// Inserts `item` at `at` (at most the number of items) with the audio and subtitle it selects.
    fn insert_item(&mut self, at: usize, item: PlaylistItem, streams: LinkStreams) {
        let at = at.min(self.items.len());
        self.pad_item_streams();
        self.items.insert(at, item);
        self.item_streams.insert(at, streams);
        self.trim_item_streams();
    }

    /// Removes item `index` and what it selects; `None` past the items.
    fn remove_item(&mut self, index: usize) -> Option<PlaylistItem> {
        if index >= self.items.len() {
            return None;
        }
        self.pad_item_streams();
        let item = self.items.remove(index);
        let _ = self.item_streams.remove(index);
        self.trim_item_streams();
        Some(item)
    }

    /// Keeps the items `keep` accepts, each with what it selects.
    pub fn retain_items(&mut self, keep: impl Fn(PlaylistItem) -> bool) {
        self.pad_item_streams();
        let (items, streams): (Vec<PlaylistItem>, Vec<LinkStreams>) = self
            .items
            .iter()
            .copied()
            .zip(self.item_streams.iter().copied())
            .filter(|(item, _)| keep(*item))
            .unzip();
        self.items = items;
        self.item_streams = streams;
        self.trim_item_streams();
    }

    /// Puts each item through `remap` (M6.1274: a chapter's or an entry's item follows it when it moves): an item it
    /// gives `None` goes, with what it selects.
    pub(crate) fn remap_items(&mut self, remap: impl Fn(PlaylistItem) -> Option<PlaylistItem>) {
        self.pad_item_streams();
        let (items, streams): (Vec<PlaylistItem>, Vec<LinkStreams>) = self
            .items
            .iter()
            .copied()
            .zip(self.item_streams.iter().copied())
            .filter_map(|(item, streams)| Some((remap(item)?, streams)))
            .unzip();
        self.items = items;
        self.item_streams = streams;
        self.trim_item_streams();
    }

    /// One entry of `item_streams` per item (what a file holds past the items goes).
    fn pad_item_streams(&mut self) {
        self.item_streams
            .resize(self.items.len(), LinkStreams::default());
    }

    /// Without the entries at the end that select nothing (none at all when no item selects anything).
    fn trim_item_streams(&mut self) {
        self.item_streams.truncate(self.items.len());
        while self
            .item_streams
            .last()
            .is_some_and(LinkStreams::is_no_change)
        {
            let _ = self.item_streams.pop();
        }
    }
}

impl Project {
    /// Adds a slideshow.
    pub fn add_slideshow(&mut self, name: Option<String>) -> Result<u64, ProjectError> {
        let id = self.alloc_id()?;
        // M6.1444: "Untitled Slideshow", numbered as Encore numbers it.
        let name = name.unwrap_or_else(|| self.timeline_name(self.words.untitled_slideshow()));

        self.slideshows.insert(
            id,
            Slideshow {
                parental_level: None,
                id,
                name,
                slides: Vec::new(),
                audio: None,
                end_action: Link::NotSet,
                end_action_streams: Default::default(),
                override_link: None,
                override_streams: Default::default(),
                menu_remote: Link::LastMenu,
                menu_remote_streams: Default::default(),
                prohibited_ops: Vec::new(),
                description: String::new(),
                // Encore counts them in timecode: 00;00;06;00 and 00;00;02;00 at the disc's rate.
                slide_duration: timecode_seconds(&self.settings, DEFAULT_SLIDE_SECONDS),
                transition: TransitionKind::None,
                transition_duration: timecode_seconds(&self.settings, 2),
                transition_options: TransitionOptions::default(),
                manual_advance: false,
                random_pan_zoom: false,
                audio_clips: Vec::new(),
                loop_audio: false,
                fit_to_audio: false,
                subtitle_colors: None,
                subtitle_color_set_name: None,
            },
        );

        Ok(id)
    }

    /// The most chapters a title of the disc may have: the programs of a DVD's, the marks of a Blu-ray's. M6.1048: the
    /// slides of a longer show that are more are in its last chapter, as Encore has them.
    #[must_use]
    pub fn most_chapters(&self) -> usize {
        match self.settings.kind {
            DiscKind::Dvd => 99,
            DiscKind::BluRay => 999,
        }
    }

    /// Borrows a slideshow.
    pub fn slideshow(&self, id: u64) -> Option<&Slideshow> {
        self.slideshows.get(&id)
    }

    /// Mutably borrows a slideshow.
    pub fn slideshow_mut(&mut self, id: u64) -> Option<&mut Slideshow> {
        self.slideshows.get_mut(&id)
    }

    /// Adds a slide to a slideshow.
    pub fn add_slide(
        &mut self,
        id: u64,
        asset: AssetId,
        duration: Tick,
    ) -> Result<usize, ProjectError> {
        let index = slideshow_slide_count(self, id)?;

        if index >= MAX_SLIDES {
            return Err(ProjectError::Invalid(format!(
                "a slideshow holds at most {MAX_SLIDES} slides"
            )));
        }

        ensure_image_asset(self, asset)?;
        ensure_slide_duration(duration)?;

        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;

        slideshow.slides.push(Slide {
            asset,
            duration,
            scale: SlideScale::default(),
            transition_out: None,
            transition_into: None,
            transition_options: TransitionOptions::default(),
            subtitle: false,
            name: String::new(),
            description: String::new(),
            subtitle_without_name: false,
            subtitle_description: false,
            subtitle_stroke: SlideStroke::default(),
            subtitle_align: NEW_SLIDE_ALIGN,
            subtitle_group: 0,
            effect: None,
            kept_effect: None,
            manual_advance: false,
        });
        // M6.1276: a slide added while Random Pan & Zoom is on gets a random pan and zoom too, as in Encore (a pick of
        // its own for the picture and the place).
        if slideshow.random_pan_zoom {
            let effect = slideshow.random_effect(asset.0, index);
            if let Some(slide) = slideshow.slides.last_mut() {
                slide.effect = Some(effect);
            }
        }
        Ok(index)
    }

    /// M6.1280: adds a slide for each image of `assets`, in that order, before the slide at `before` (`None`: at the
    /// end), each shown for `duration`: pictures dropped on Encore's slideshow viewer, which go in where they are
    /// dropped. Nothing is added when one of them is not an image. Returns the new slides' indices.
    pub fn insert_slides(
        &mut self,
        id: u64,
        assets: &[AssetId],
        before: Option<usize>,
        duration: Tick,
    ) -> Result<Vec<usize>, ProjectError> {
        let count = slideshow_slide_count(self, id)?;
        if assets.is_empty() {
            return Err(ProjectError::Invalid("no pictures to add".to_string()));
        }
        if count.saturating_add(assets.len()) > MAX_SLIDES {
            return Err(ProjectError::Invalid(format!(
                "a slideshow holds at most {MAX_SLIDES} slides"
            )));
        }
        if before.is_some_and(|before| before > count) {
            return Err(ProjectError::Invalid(
                "slide index out of range".to_string(),
            ));
        }
        for asset in assets {
            ensure_image_asset(self, *asset)?;
        }
        ensure_slide_duration(duration)?;
        let mut added = Vec::with_capacity(assets.len());
        for asset in assets {
            added.push(self.add_slide(id, *asset, duration)?);
        }
        match before {
            Some(before) if before < count => self.move_slides(id, &added, before),
            _ => Ok(added),
        }
    }

    /// M6.1276: removes the slides at `slides` (indices, each once) together: Delete with several slides chosen in the
    /// slideshow viewer, as Encore's Remove Slides.
    pub fn remove_slides(&mut self, id: u64, slides: &[usize]) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let count = slideshow.slides.len();
        let mut gone = vec![false; count];
        for index in slides {
            match gone.get_mut(*index) {
                Some(seen) if !*seen => *seen = true,
                Some(_) => {
                    return Err(ProjectError::Invalid("a slide is named twice".to_string()));
                }
                None => {
                    return Err(ProjectError::Invalid(
                        "slide index out of range".to_string(),
                    ));
                }
            }
        }
        if slides.is_empty() {
            return Err(ProjectError::Invalid("no slides named".to_string()));
        }
        let mut place = 0_usize;
        slideshow.slides.retain(|_| {
            let keep = !gone.get(place).copied().unwrap_or(false);
            place = place.saturating_add(1);
            keep
        });
        Ok(())
    }

    /// Removes a slide by index.
    pub fn remove_slide(&mut self, id: u64, index: usize) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;

        if index >= slideshow.slides.len() {
            return Err(ProjectError::Invalid(
                "slide index out of range".to_string(),
            ));
        }

        slideshow.slides.remove(index);
        Ok(())
    }

    /// Moves the slides at `slides` (indices, each once) to the gap before the slide now at `before` (the number of
    /// slides for the end), keeping their order in the show: dragging slides in the slideshow viewer (M6.1273).
    /// Returns where the moved slides are afterwards, in the show's order.
    pub fn move_slides(
        &mut self,
        id: u64,
        slides: &[usize],
        before: usize,
    ) -> Result<Vec<usize>, ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let count = slideshow.slides.len();
        if slides.is_empty() {
            return Err(ProjectError::Invalid("no slides to move".to_string()));
        }
        if before > count {
            return Err(ProjectError::Invalid(
                "slide index out of range".to_string(),
            ));
        }
        let mut chosen = vec![false; count];
        for &index in slides {
            match chosen.get_mut(index) {
                Some(seen) if !*seen => *seen = true,
                Some(_) => {
                    return Err(ProjectError::Invalid("a slide is listed twice".to_string()));
                }
                None => {
                    return Err(ProjectError::Invalid(
                        "slide index out of range".to_string(),
                    ));
                }
            }
        }

        let all = std::mem::take(&mut slideshow.slides);
        let mut moved = Vec::with_capacity(slides.len());
        let mut rest = Vec::with_capacity(count);
        let mut at = 0_usize;
        for (index, (slide, chosen)) in all.into_iter().zip(chosen).enumerate() {
            if chosen {
                moved.push(slide);
            } else {
                if index < before {
                    at = at.saturating_add(1);
                }
                rest.push(slide);
            }
        }
        let places = (at..at.saturating_add(moved.len())).collect();
        let tail = rest.split_off(at.min(rest.len()));
        rest.extend(moved);
        rest.extend(tail);
        slideshow.slides = rest;
        Ok(places)
    }

    /// Changes one slide's duration.
    pub fn set_slide_duration(
        &mut self,
        id: u64,
        index: usize,
        duration: Tick,
    ) -> Result<(), ProjectError> {
        ensure_slide_duration(duration)?;
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let slide = slideshow
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.duration = duration;
        Ok(())
    }

    /// Gives one slide its own transition out of it, or `None` to follow the show again (M6.1283: the last slide's is
    /// kept, as Encore's, but plays nowhere).
    pub fn set_slide_transition(
        &mut self,
        id: u64,
        index: usize,
        transition: Option<SlideTransition>,
    ) -> Result<(), ProjectError> {
        if let Some(transition) = transition
            && (transition.duration < MIN_TRANSITION_DURATION
                || transition.duration > MAX_TRANSITION_DURATION)
        {
            return Err(ProjectError::Invalid(
                "transition duration must be between 0.1 and 10 seconds".to_string(),
            ));
        }
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let slide = slideshow
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.transition_out = transition;
        Ok(())
    }

    /// M6.1286: gives one slide's transition the options `options` (Encore's Direction, Reverse, Border, Anti-Aliasing
    /// and Position; kept whatever its kind, as Encore keeps them).
    pub fn set_slide_transition_options(
        &mut self,
        id: u64,
        index: usize,
        options: TransitionOptions,
    ) -> Result<(), ProjectError> {
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.transition_options = options;
        Ok(())
    }

    /// Changes how one slide fills the frame.
    pub fn set_slide_scale(
        &mut self,
        id: u64,
        index: usize,
        scale: SlideScale,
    ) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let slide = slideshow
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.scale = scale;
        Ok(())
    }

    /// Encore's "Pan & Zoom" on a slide: `None` turns it off, keeping its values (M6.1280, as Encore's).
    pub fn set_slide_effect(
        &mut self,
        id: u64,
        index: usize,
        effect: Option<SlideEffect>,
    ) -> Result<(), ProjectError> {
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        match effect {
            Some(effect) => slide.set_pan_zoom(true, effect),
            None => {
                let values = slide.pan_zoom();
                slide.set_pan_zoom(false, values);
            }
        }
        Ok(())
    }

    /// Encore's "Pan & Zoom" on a slide, on or off, with the values `values` (kept while it is off: M6.1280).
    pub fn set_slide_pan_zoom(
        &mut self,
        id: u64,
        index: usize,
        on: bool,
        values: SlideEffect,
    ) -> Result<(), ProjectError> {
        self.slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?
            .set_pan_zoom(on, values);
        Ok(())
    }

    /// M6.1280: Encore's Paste Attributes: gives the slides at `slides` (indices) the transition and the Pan & Zoom of
    /// `attributes`. The last slide, which cannot have a transition (a slide's transition is the cut out of it,
    /// M6.1283), is left as it is, as Encore leaves it. Returns the slides changed.
    pub fn paste_slide_attributes(
        &mut self,
        id: u64,
        slides: &[usize],
        attributes: SlideAttributes,
    ) -> Result<Vec<usize>, ProjectError> {
        if let Some(transition) = attributes.transition
            && (transition.duration < MIN_TRANSITION_DURATION
                || transition.duration > MAX_TRANSITION_DURATION)
        {
            return Err(ProjectError::Invalid(
                "transition duration must be between 0.1 and 10 seconds".to_string(),
            ));
        }
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let count = slideshow.slides.len();
        if let Some(index) = slides.iter().find(|index| **index >= count) {
            return Err(ProjectError::Invalid(format!(
                "slide index {index} out of range"
            )));
        }
        let mut changed: Vec<usize> = slides
            .iter()
            .copied()
            .filter(|index| index.saturating_add(1) < count)
            .collect();
        changed.sort_unstable();
        changed.dedup();
        for index in &changed {
            if let Some(slide) = slideshow.slides.get_mut(*index) {
                slide.transition_out = attributes.transition;
                slide.transition_options = attributes.options;
                slide.set_pan_zoom(attributes.pan_zoom, attributes.values);
            }
        }
        Ok(changed)
    }

    /// Encore's "Random Pan & Zoom" of a slideshow (M6.1276, as Encore's): turned on, it writes a random pan and zoom
    /// picked from `seed` into every slide, over the slide's own (also when it is on already: new picks, as each time
    /// Encore's is turned on); turned off, it turns every slide's pan and zoom off (when it was on; else nothing changes),
    /// keeping the values (M6.1280).
    pub fn set_slideshow_random_pan_zoom(
        &mut self,
        id: u64,
        on: bool,
        seed: u64,
    ) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        if on {
            let picks: Vec<SlideEffect> = (0..slideshow.slides.len())
                .map(|index| slideshow.random_effect(seed, index))
                .collect();
            for (slide, effect) in slideshow.slides.iter_mut().zip(picks) {
                slide.set_pan_zoom(true, effect);
            }
        } else if slideshow.random_pan_zoom {
            // M6.1280: each slide keeps its values (greyed), as in Encore.
            for slide in &mut slideshow.slides {
                let values = slide.pan_zoom();
                slide.set_pan_zoom(false, values);
            }
        }
        slideshow.random_pan_zoom = on;
        Ok(())
    }

    /// M6.1276: a project of schema 1 (0.1.0-alpha.29 and the builds before M6.1276) read: there Random Pan & Zoom gave
    /// each slide without a pan and zoom of its own a random one when the disc was built (the pick of its place in the
    /// show). Those picks are written into the slides, so the show plays as it did and its tiles show them.
    pub(crate) fn write_random_pan_zoom(&mut self) {
        for slideshow in self.slideshows.values_mut() {
            if !slideshow.random_pan_zoom {
                continue;
            }
            for (index, slide) in slideshow.slides.iter_mut().enumerate() {
                if slide.effect.is_none() {
                    slide.effect = Some(SlideEffect::random(index as u64));
                }
            }
        }
    }

    /// M6.1283: a project from before (any schema: the builds before M6.1283 wrote version 2 too) gave a slide the
    /// transition into it (`transition`); now, as in Encore, a slide's transition is the cut out of it. Each is moved onto
    /// the slide before, so the show plays as it did. The first slide's is dropped: no cut leads into it, and it never
    /// played. A slide before that has one of its own already (a file cannot have both) keeps it.
    pub(crate) fn move_slide_transitions_out(&mut self) {
        for slideshow in self.slideshows.values_mut() {
            let into: Vec<Option<SlideTransition>> = slideshow
                .slides
                .iter_mut()
                .map(|slide| slide.transition_into.take())
                .collect();
            for (before, transition) in slideshow.slides.iter_mut().zip(into.into_iter().skip(1)) {
                if before.transition_out.is_none() {
                    before.transition_out = transition;
                }
            }
        }
    }

    /// Encore's "Create Subtitle" on a slide: its name becomes a subtitle shown while the slide is up.
    pub fn set_slide_subtitle(
        &mut self,
        id: u64,
        index: usize,
        on: bool,
    ) -> Result<(), ProjectError> {
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.subtitle = on;
        Ok(())
    }

    /// Changes the slideshow's slide duration; the slides that matched the old one follow (Encore's "match
    /// slideshow setting").
    pub fn set_slideshow_slide_duration(
        &mut self,
        id: u64,
        duration: Tick,
    ) -> Result<(), ProjectError> {
        ensure_slide_duration(duration)?;
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let old = slideshow.slide_duration;
        slideshow.slide_duration = duration;
        for slide in &mut slideshow.slides {
            if slide.duration == old {
                slide.duration = duration;
            }
        }
        Ok(())
    }

    /// Sets the slideshow's transition and its length.
    pub fn set_transition(
        &mut self,
        id: u64,
        kind: TransitionKind,
        duration: Tick,
    ) -> Result<(), ProjectError> {
        if duration < MIN_TRANSITION_DURATION || duration > MAX_TRANSITION_DURATION {
            return Err(ProjectError::Invalid(
                "transition duration must be between 0.1 and 10 seconds".to_string(),
            ));
        }
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        slideshow.transition = kind;
        slideshow.transition_duration = duration;
        Ok(())
    }

    /// M6.1286: gives the slideshow's transition the options `options` (its Transition tab's, as Encore's).
    pub fn set_transition_options(
        &mut self,
        id: u64,
        options: TransitionOptions,
    ) -> Result<(), ProjectError> {
        self.slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .transition_options = options;
        Ok(())
    }

    /// Appends an audio clip to a slideshow (an older single `audio` becomes the first clip).
    pub fn add_slideshow_audio(&mut self, id: u64, asset: AssetId) -> Result<usize, ProjectError> {
        ensure_audio_asset(self, asset)?;
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        if slideshow.audio_clips.len() >= MAX_SOUNDS {
            return Err(ProjectError::Invalid(format!(
                "a slideshow holds at most {MAX_SOUNDS} sounds"
            )));
        }
        if slideshow.audio_clips.is_empty()
            && let Some(first) = slideshow.audio
        {
            slideshow.audio_clips.push(first);
        }
        slideshow.audio_clips.push(asset);
        slideshow.audio = slideshow.audio_clips.first().copied();
        Ok(slideshow.audio_clips.len().saturating_sub(1))
    }

    /// Removes one audio clip of a slideshow.
    pub fn remove_slideshow_audio(&mut self, id: u64, index: usize) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        if slideshow.audio_clips.is_empty()
            && let Some(first) = slideshow.audio
        {
            slideshow.audio_clips.push(first);
        }
        if index >= slideshow.audio_clips.len() {
            return Err(ProjectError::Invalid(
                "audio clip index out of range".to_string(),
            ));
        }
        let _ = slideshow.audio_clips.remove(index);
        slideshow.audio = slideshow.audio_clips.first().copied();
        Ok(())
    }

    /// Turns one slide's manual advance on or off.
    pub fn set_slide_manual_advance(
        &mut self,
        id: u64,
        slide: usize,
        manual: bool,
    ) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        let slide = slideshow
            .slides
            .get_mut(slide)
            .ok_or_else(|| ProjectError::Invalid("slide does not exist".to_string()))?;
        slide.manual_advance = manual;
        Ok(())
    }

    /// Turns manual advance on or off.
    pub fn set_manual_advance(&mut self, id: u64, manual: bool) -> Result<(), ProjectError> {
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        slideshow.manual_advance = manual;
        Ok(())
    }

    /// Adds a playlist.
    pub fn add_playlist(&mut self, name: Option<String>) -> Result<u64, ProjectError> {
        let id = self.alloc_id()?;
        // M6.1444: "Untitled Playlist", numbered as Encore numbers it.
        let name = name.unwrap_or_else(|| self.untitled_playlist());

        self.playlists.insert(
            id,
            Playlist {
                id,
                name,
                items: Vec::new(),
                item_streams: Vec::new(),
                end_action: Link::NotSet,
                end_action_streams: Default::default(),
            },
        );

        Ok(id)
    }

    /// Borrows a playlist.
    pub fn playlist(&self, id: u64) -> Option<&Playlist> {
        self.playlists.get(&id)
    }

    /// Mutably borrows a playlist.
    pub fn playlist_mut(&mut self, id: u64) -> Option<&mut Playlist> {
        self.playlists.get_mut(&id)
    }

    /// Adds a timeline to the end of a playlist.
    pub fn add_playlist_item(
        &mut self,
        id: u64,
        timeline: TimelineId,
    ) -> Result<usize, ProjectError> {
        self.add_playlist_entry(id, PlaylistItem::Timeline(timeline), None)
    }

    /// Adds an item (a timeline, slideshow or chapter playlist, or M6.1274 a timeline's chapter or a chapter playlist's
    /// entry) to a playlist, at `at` or the end; returns its index.
    pub fn add_playlist_entry(
        &mut self,
        id: u64,
        item: PlaylistItem,
        at: Option<usize>,
    ) -> Result<usize, ProjectError> {
        self.add_playlist_entry_with(id, item, at, LinkStreams::default())
    }

    /// [`Project::add_playlist_entry`] with the audio and subtitle the item selects before it plays (Encore's Specify
    /// Link, M6.1262).
    pub fn add_playlist_entry_with(
        &mut self,
        id: u64,
        item: PlaylistItem,
        at: Option<usize>,
        streams: LinkStreams,
    ) -> Result<usize, ProjectError> {
        let count = playlist_item_count(self, id)?;

        if count >= MAX_PLAYLIST_ITEMS {
            return Err(ProjectError::Invalid(
                "playlist has too many items".to_string(),
            ));
        }
        if let Some(missing) = item.missing_in(self) {
            return Err(ProjectError::Invalid(format!("{missing} does not exist")));
        }
        let at = at.unwrap_or(count);
        if at > count {
            return Err(ProjectError::Invalid(
                "playlist item index out of range".to_string(),
            ));
        }

        let playlist = self
            .playlists
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("playlist does not exist".to_string()))?;

        playlist.insert_item(at, item, streams);
        Ok(at)
    }

    /// Moves playlist item `from` so that it sits at `to`.
    pub fn move_playlist_item(
        &mut self,
        id: u64,
        from: usize,
        to: usize,
    ) -> Result<(), ProjectError> {
        let playlist = self
            .playlists
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("playlist does not exist".to_string()))?;
        if from >= playlist.items.len() || to >= playlist.items.len() {
            return Err(ProjectError::Invalid(
                "playlist item index out of range".to_string(),
            ));
        }
        // The item takes what it selects along (M6.1262).
        let streams = playlist.item_streams_of(from);
        if let Some(item) = playlist.remove_item(from) {
            playlist.insert_item(to, item, streams);
        }
        Ok(())
    }

    /// Removes a playlist item by index.
    pub fn remove_playlist_item(&mut self, id: u64, index: usize) -> Result<(), ProjectError> {
        let playlist = self
            .playlists
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("playlist does not exist".to_string()))?;

        if index >= playlist.items.len() {
            return Err(ProjectError::Invalid(
                "playlist item index out of range".to_string(),
            ));
        }

        let _ = playlist.remove_item(index);
        Ok(())
    }
}

fn slideshow_slide_count(project: &Project, id: u64) -> Result<usize, ProjectError> {
    project
        .slideshows
        .get(&id)
        .map(|slideshow| slideshow.slides.len())
        .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))
}

fn playlist_item_count(project: &Project, id: u64) -> Result<usize, ProjectError> {
    project
        .playlists
        .get(&id)
        .map(|playlist| playlist.items.len())
        .ok_or_else(|| ProjectError::Invalid("playlist does not exist".to_string()))
}

fn ensure_audio_asset(project: &Project, asset: AssetId) -> Result<(), ProjectError> {
    match project.assets.get(&asset) {
        Some(item) if item.kind == AssetKind::Audio => Ok(()),
        Some(_) => Err(ProjectError::Invalid("asset is not audio".to_string())),
        None => Err(ProjectError::Invalid("asset does not exist".to_string())),
    }
}

fn ensure_image_asset(project: &Project, asset: AssetId) -> Result<(), ProjectError> {
    let kind = project
        .assets
        .get(&asset)
        .map(|asset| asset.kind)
        .ok_or_else(|| ProjectError::Invalid("asset does not exist".to_string()))?;

    if kind != AssetKind::Image {
        return Err(ProjectError::Invalid("asset is not an image".to_string()));
    }

    Ok(())
}

fn ensure_slide_duration(duration: Tick) -> Result<(), ProjectError> {
    if duration < MIN_SLIDE_DURATION || duration > MAX_SLIDE_DURATION {
        return Err(ProjectError::Invalid(
            "slide duration must be between 0.5 seconds and 1 hour".to_string(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{AssetId, Project, Tick, TimelineId};
    use super::{Link, Playlist, PlaylistItem};
    use std::error::Error;
    use std::path::Path;

    /// M6.873: a slideshow's remote menu is the last menu unless it is set (older files have none), and its links follow
    /// what they name.
    #[test]
    fn a_slideshows_links_are_kept_copied_and_cleared() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let show = project.add_slideshow(None)?;
        let written = serde_json::to_string(&project)?;
        assert!(!written.contains("menuRemote") && !written.contains("overrideLink"));
        let read: Project = serde_json::from_str(&written)?;
        let found = read.slideshow(show).ok_or("no slideshow")?;
        assert_eq!(found.menu_remote, Link::LastMenu);

        let itself = Link::Slideshow { id: show };
        let found = project.slideshow_mut(show).ok_or("no slideshow")?;
        found.menu_remote = itself.clone();
        found.override_link = Some(itself.clone());
        let read: Project = serde_json::from_str(&serde_json::to_string(&project)?)?;
        assert_eq!(read, project);
        let crate::Duplicate::Slideshow(twin) =
            project.duplicate(crate::Duplicate::Slideshow(show))?
        else {
            return Err("not a slideshow".into());
        };
        let copy = project.slideshow(twin).ok_or("no copy")?;
        assert_eq!(copy.menu_remote, Link::Slideshow { id: twin });
        // The original goes: nothing points at it any more.
        let found = project.slideshow_mut(twin).ok_or("no copy")?;
        (found.menu_remote, found.override_link) = (itself.clone(), Some(itself));
        project.remove_slideshow(show)?;
        let left = project.slideshow(twin).ok_or("no copy")?;
        assert_eq!(left.menu_remote, Link::NotSet);
        assert_eq!(left.override_link, Some(Link::NotSet));
        Ok(())
    }

    /// M6.1048: the slides of a show longer than a title's chapters are in the last chapter, and play on there to the
    /// show's last one.
    #[test]
    fn the_slides_past_the_last_chapter_play_on() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        assert_eq!(project.most_chapters(), 99);
        let image = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;
        for count in 1..=103_usize {
            project.add_slide(id, image, Tick(super::TICKS_PER_SECOND))?;
            let show = project.slideshow_mut(id).ok_or("slideshow")?;
            show.manual_advance = true;
            let held = show.held_slides(99);
            let playing_on: Vec<usize> = (0..count)
                .filter(|index| held.get(*index) == Some(&false))
                .collect();
            let expected: Vec<usize> = (98..count.max(99) - 1).collect();
            assert_eq!(playing_on, expected, "{count}");
            assert_eq!(show.held_chapters(99), vec![true; count.min(99)], "{count}");
        }
        // A slide's own choice: the 50th, the 100th (in the last chapter) and the last one.
        let show = project.slideshow_mut(id).ok_or("slideshow")?;
        show.manual_advance = false;
        for index in [49, 99] {
            show.slides.get_mut(index).ok_or("slide")?.manual_advance = true;
        }
        let held = |chapters: Vec<bool>| -> Vec<usize> {
            (0..chapters.len())
                .filter(|at| chapters.get(*at) == Some(&true))
                .collect()
        };
        assert_eq!(held(show.held_slides(99)), [49]);
        assert_eq!(held(show.held_chapters(99)), [49]);
        assert_eq!(held(show.held_slides(999)), [49, 99]);
        show.slides.last_mut().ok_or("slide")?.manual_advance = true;
        assert_eq!(held(show.held_slides(99)), [49, 102]);
        assert_eq!(held(show.held_chapters(99)), [49, 98]);
        project.settings.kind = crate::DiscKind::BluRay;
        assert_eq!(project.most_chapters(), 999);
        Ok(())
    }

    #[test]
    fn a_new_slideshow_counts_its_lengths_in_timecode() -> Result<(), Box<dyn Error>> {
        // NTSC: 00;00;06;00 is 180 frames, so three slides make 00;00;18;00 (as in Encore), not 00;00;17;29.
        let mut project = Project::default();
        let image = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;
        let duration = project.slideshow(id).ok_or("slideshow")?.slide_duration;
        for _ in 0..3 {
            let _ = project.add_slide(id, image, duration)?;
        }
        let show = project.slideshow(id).ok_or("slideshow")?;
        let total = Tick(show.slides.iter().map(|slide| slide.duration.0).sum());
        assert_eq!(
            crate::format_time(show.slide_duration, &project.settings),
            "00;00;06;00"
        );
        assert_eq!(
            crate::format_time(show.transition_duration, &project.settings),
            "00;00;02;00"
        );
        assert_eq!(crate::format_time(total, &project.settings), "00;00;18;00");
        // PAL: whole seconds.
        project.settings.standard = crate::VideoStandard::Pal;
        let pal = project.add_slideshow(None)?;
        let pal_length = project.slideshow(pal).ok_or("slideshow")?.slide_duration;
        assert_eq!(pal_length, super::DEFAULT_SLIDE_DURATION);
        Ok(())
    }

    /// M6.1047: with "Fit Slideshow to Audio Duration" each slide is up for the same time, whatever its own length is.
    #[test]
    fn a_fitted_shows_slides_have_one_length() -> Result<(), Box<dyn Error>> {
        const SECOND: i64 = super::TICKS_PER_SECOND;
        let mut project = Project::default();
        let image = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;
        for seconds in [6, 10, 2] {
            project.add_slide(id, image, Tick(seconds * SECOND))?;
        }
        let show = project.slideshow_mut(id).ok_or("slideshow")?;
        let own = [6, 10, 2].map(|seconds| Tick(seconds * SECOND));
        assert!(show.lengths_differ());
        assert_eq!(show.lengths_shown(Some(30.0)), own);
        show.fit_to_audio = true;
        assert_eq!(show.lengths_shown(Some(30.0)), [Tick(10 * SECOND); 3]);
        assert_eq!(show.lengths_shown(Some(4.5)), [Tick(SECOND * 3 / 2); 3]);
        // M6.1048: but not for less than a picture, however short the sound is.
        assert_eq!(show.lengths_shown(Some(0.05)), [Tick(SECOND / 10); 3]);
        for unknown in [None, Some(0.0), Some(f64::NAN), Some(-1.0)] {
            assert_eq!(show.lengths_shown(unknown), own);
        }
        show.slides.truncate(1);
        assert!(!show.lengths_differ());
        show.slides.clear();
        assert!(!show.lengths_differ() && show.lengths_shown(Some(1.0)).is_empty());
        Ok(())
    }

    #[test]
    fn add_and_remove_slides() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let image = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;

        assert_eq!(
            project.slideshow(id).ok_or("missing slideshow")?.name,
            // M6.1444: Encore's name (it was "Slideshow 1").
            "Untitled Slideshow"
        );

        let index = project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        assert_eq!(index, 0);

        let slideshow = project.slideshow(id).ok_or("missing slideshow")?;
        assert_eq!(slideshow.slides.len(), 1);
        assert_eq!(
            slideshow.slides.first().ok_or("missing slide")?.asset,
            image
        );
        assert_eq!(
            slideshow.slides.first().ok_or("missing slide")?.duration,
            Tick(5000 * 254_016_000)
        );

        project.remove_slide(id, 0)?;
        assert!(
            project
                .slideshow(id)
                .ok_or("missing slideshow")?
                .slides
                .is_empty()
        );
        assert!(project.remove_slide(id, 0).is_err());

        Ok(())
    }

    /// M6.1273: slides move to a gap and keep their order; bad indices are refused and change nothing.
    #[test]
    fn move_slides_to_a_gap() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let mut images = Vec::new();
        for n in 0..5 {
            let image = project.add_asset(Path::new(&format!("s{n}.png")))?;
            images.push(image);
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let order = |project: &Project| -> Vec<usize> {
            project.slideshow(id).map_or_else(Vec::new, |show| {
                show.slides
                    .iter()
                    .filter_map(|slide| images.iter().position(|image| *image == slide.asset))
                    .collect()
            })
        };

        // The first slide to the end, then back to the front.
        assert_eq!(project.move_slides(id, &[0], 5)?, vec![4]);
        assert_eq!(order(&project), vec![1, 2, 3, 4, 0]);
        assert_eq!(project.move_slides(id, &[4], 0)?, vec![0]);
        assert_eq!(order(&project), vec![0, 1, 2, 3, 4]);
        // Two apart, listed out of order, go together before the slide at 3, in the show's order.
        assert_eq!(project.move_slides(id, &[4, 1], 3)?, vec![2, 3]);
        assert_eq!(order(&project), vec![0, 2, 1, 4, 3]);
        // Into the gap they are in already: nothing moves.
        assert_eq!(project.move_slides(id, &[2], 2)?, vec![2]);
        assert_eq!(order(&project), vec![0, 2, 1, 4, 3]);

        assert!(project.move_slides(id, &[], 0).is_err());
        assert!(project.move_slides(id, &[5], 0).is_err());
        assert!(project.move_slides(id, &[1, 1], 0).is_err());
        assert!(project.move_slides(id, &[1], 6).is_err());
        assert!(project.move_slides(id + 1, &[1], 0).is_err());
        assert_eq!(order(&project), vec![0, 2, 1, 4, 3]);
        Ok(())
    }

    /// M6.1276: slides apart are removed together; bad indices are refused and change nothing.
    #[test]
    fn remove_slides_together() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let mut images = Vec::new();
        for n in 0..5 {
            let image = project.add_asset(Path::new(&format!("s{n}.png")))?;
            images.push(image);
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let order = |project: &Project| -> Vec<usize> {
            project.slideshow(id).map_or_else(Vec::new, |show| {
                show.slides
                    .iter()
                    .filter_map(|slide| images.iter().position(|image| *image == slide.asset))
                    .collect()
            })
        };
        assert!(project.remove_slides(id, &[]).is_err());
        assert!(project.remove_slides(id, &[1, 5]).is_err());
        assert!(project.remove_slides(id, &[3, 3]).is_err());
        assert!(project.remove_slides(id + 1, &[1]).is_err());
        assert_eq!(order(&project), vec![0, 1, 2, 3, 4]);
        project.remove_slides(id, &[3, 0])?;
        assert_eq!(order(&project), vec![1, 2, 4]);
        Ok(())
    }

    /// M6.1276, as in Encore: Random Pan & Zoom turned on writes a random pan and zoom into every slide, over the slide's
    /// own (one of the sixteen pans that move, with any zoom), a new pick each time; turned off, it turns every slide's
    /// off. A slide added while it is on gets one too.
    #[test]
    fn random_pan_and_zoom_is_written_into_the_slides() -> Result<(), Box<dyn Error>> {
        use super::{SlideEffect, SlidePan, SlideZoom};
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let image = project.add_asset(Path::new("s.png"))?;
        for _ in 0..40 {
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let own = SlideEffect {
            pan: SlidePan::None,
            zoom: SlideZoom::Out,
        };
        project.set_slide_effect(id, 2, Some(own))?;
        let effects = |project: &Project| -> Vec<Option<SlideEffect>> {
            project.slideshow(id).map_or_else(Vec::new, |show| {
                show.slides.iter().map(|slide| slide.effect).collect()
            })
        };

        project.set_slideshow_random_pan_zoom(id, true, 7)?;
        let first = effects(&project);
        assert!(
            first
                .iter()
                .all(|effect| { effect.is_some_and(|effect| effect.pan != SlidePan::None) })
        );
        assert_ne!(first.get(2).copied().flatten(), Some(own));
        let picked = |effects: &[Option<SlideEffect>], wanted: &dyn Fn(SlideEffect) -> bool| {
            effects
                .iter()
                .flatten()
                .filter(|effect| wanted(**effect))
                .count()
        };
        for zoom in SlideZoom::ALL {
            assert!(
                picked(&first, &|effect| effect.zoom == zoom) >= 4,
                "{zoom:?}"
            );
        }
        let pans: std::collections::BTreeSet<&str> = first
            .iter()
            .flatten()
            .map(|effect| effect.pan.as_str())
            .collect();
        assert!(pans.len() >= 10, "{pans:?}");
        // The same seed, the same picks; another, others.
        project.set_slideshow_random_pan_zoom(id, true, 7)?;
        assert_eq!(effects(&project), first);
        project.set_slideshow_random_pan_zoom(id, true, 8)?;
        assert_ne!(effects(&project), first);
        // A slide added while it is on.
        let added = project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        assert!(effects(&project).get(added).copied().flatten().is_some());

        project.set_slideshow_random_pan_zoom(id, false, 0)?;
        assert!(effects(&project).iter().all(Option::is_none));
        // Off when it is off already changes no slide.
        project.set_slide_effect(id, 0, Some(own))?;
        project.set_slideshow_random_pan_zoom(id, false, 0)?;
        assert_eq!(effects(&project).first().copied().flatten(), Some(own));
        let added = project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        assert_eq!(effects(&project).get(added).copied().flatten(), None);
        Ok(())
    }

    /// M6.1280: a slide's pan and zoom values are kept while its Pan & Zoom is off, and given back when it is on again
    /// (as in Encore, where they stay greyed); Random Pan & Zoom turned off keeps each slide's picks so.
    #[test]
    fn pan_and_zoom_values_are_kept_while_off() -> Result<(), Box<dyn Error>> {
        use super::{SlideEffect, SlidePan, SlideZoom};
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let image = project.add_asset(Path::new("s.png"))?;
        for _ in 0..3 {
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let slide = |project: &Project, index: usize| {
            project
                .slideshow(id)
                .and_then(|show| show.slides.get(index))
                .cloned()
        };
        let own = SlideEffect {
            pan: SlidePan::Left,
            zoom: SlideZoom::Out,
        };
        project.set_slide_effect(id, 1, Some(own))?;
        project.set_slide_effect(id, 1, None)?;
        let off = slide(&project, 1).ok_or("slide")?;
        assert_eq!(
            (off.effect, off.kept_effect, off.pan_zoom()),
            (None, Some(own), own)
        );
        project.set_slide_pan_zoom(id, 1, true, off.pan_zoom())?;
        let on = slide(&project, 1).ok_or("slide")?;
        assert_eq!((on.effect, on.kept_effect), (Some(own), None));
        // Default values are not kept (they are what an untouched slide shows).
        project.set_slide_pan_zoom(id, 2, false, SlideEffect::default())?;
        assert_eq!(slide(&project, 2).ok_or("slide")?.kept_effect, None);

        project.set_slideshow_random_pan_zoom(id, true, 3)?;
        let picks: Vec<Option<SlideEffect>> = (0..3)
            .map(|index| slide(&project, index).and_then(|slide| slide.effect))
            .collect();
        project.set_slideshow_random_pan_zoom(id, false, 0)?;
        for (index, pick) in picks.iter().enumerate() {
            let slide = slide(&project, index).ok_or("slide")?;
            assert_eq!(slide.effect, None);
            assert_eq!(Some(slide.pan_zoom()), *pick, "{index}");
        }
        Ok(())
    }

    /// M6.1280: Paste Attributes gives the chosen slides the copied transition and Pan & Zoom (off with its values too),
    /// nothing else; the last slide, which cannot have a transition (M6.1283: the cut out of it), is left as it is.
    /// M6.1286: the transition's options go with it, the border's colour as it is (Encore's came out yellow).
    #[test]
    fn slide_attributes_are_pasted() -> Result<(), Box<dyn Error>> {
        use super::{
            SlideEffect, SlidePan, SlideTransition, SlideZoom, TransitionAntiAliasing,
            TransitionDirection, TransitionKind, TransitionOptions,
        };
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let image = project.add_asset(Path::new("s.png"))?;
        for _ in 0..4 {
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let wipe = SlideTransition {
            kind: TransitionKind::Wipe,
            duration: Tick(254_016_000_000),
        };
        let values = SlideEffect {
            pan: SlidePan::NorthToCenter,
            zoom: SlideZoom::Out,
        };
        let options = TransitionOptions {
            direction: TransitionDirection::NorthwestToSoutheast,
            reverse: true,
            border_width: 12,
            border_color: [255, 0, 255],
            anti_aliasing: TransitionAntiAliasing::High,
            position: [360, 240],
        };
        project.set_slide_transition(id, 1, Some(wipe))?;
        project.set_slide_transition_options(id, 1, options)?;
        project.set_slide_pan_zoom(id, 1, false, values)?;
        project.set_slide_manual_advance(id, 1, true)?;
        let slides = |project: &Project| project.slideshow(id).map(|show| show.slides.clone());
        let source = slides(&project)
            .and_then(|all| all.get(1).cloned())
            .ok_or("slide")?;
        assert!(source.has_attributes());
        let attributes = source.attributes();
        assert_eq!(
            (
                attributes.transition,
                attributes.options,
                attributes.pan_zoom,
                attributes.values
            ),
            (Some(wipe), options, false, values)
        );
        project.set_slide_pan_zoom(id, 0, true, SlideEffect::default())?;
        assert_eq!(
            project.paste_slide_attributes(id, &[0, 3, 2, 0], attributes)?,
            vec![0, 2]
        );
        let all = slides(&project).ok_or("show")?;
        for index in [0, 2] {
            let slide = all.get(index).ok_or("slide")?;
            assert_eq!(slide.attributes(), attributes, "{index}");
            assert!(!slide.manual_advance);
        }
        assert_eq!(
            all.get(3)
                .map(|slide| (slide.transition_out, slide.effect, slide.kept_effect)),
            Some((None, None, None))
        );
        assert!(
            all.get(3)
                .is_some_and(|slide| slide.transition_options.is_default())
        );
        // A slide with neither a transition of its own nor Pan & Zoom on has none to copy (kept values do not count).
        assert!(!all.get(3).ok_or("slide")?.has_attributes());
        let mut kept_only = all.get(2).cloned().ok_or("slide")?;
        kept_only.transition_out = None;
        assert!(!kept_only.has_attributes());
        assert!(
            project
                .paste_slide_attributes(id, &[4], attributes)
                .is_err()
        );
        Ok(())
    }

    /// M6.1286: a slide's transition options stay while its kind changes and while it matches the show (as Encore keeps
    /// them); the show has its own. Written only when they are not Encore's first settings.
    #[test]
    fn transition_options_are_kept_whatever_the_kind() -> Result<(), Box<dyn Error>> {
        use super::{SlideTransition, TransitionDirection, TransitionKind, TransitionOptions};
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let image = project.add_asset(Path::new("s.png"))?;
        for _ in 0..2 {
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }
        let options = TransitionOptions {
            direction: TransitionDirection::NorthToSouth,
            border_width: 12,
            border_color: [255, 0, 255],
            ..TransitionOptions::default()
        };
        let own = |kind| {
            Some(SlideTransition {
                kind,
                duration: Tick(254_016_000_000),
            })
        };
        project.set_slide_transition(id, 0, own(TransitionKind::Wipe))?;
        project.set_slide_transition_options(id, 0, options)?;
        for transition in [
            own(TransitionKind::Push),
            None,
            own(TransitionKind::ClockWipe),
        ] {
            project.set_slide_transition(id, 0, transition)?;
            let slide = project
                .slideshow(id)
                .and_then(|show| show.slides.first())
                .ok_or("slide")?;
            assert_eq!(slide.transition_options, options);
        }
        let show_options = TransitionOptions {
            reverse: true,
            ..TransitionOptions::default()
        };
        project.set_transition_options(id, show_options)?;
        let show = project.slideshow(id).ok_or("show")?;
        assert_eq!(show.transition_options, show_options);
        let written = serde_json::to_value(show)?;
        assert_eq!(
            written["transitionOptions"],
            serde_json::json!({ "reverse": true })
        );
        assert_eq!(
            written["slides"][0]["transitionOptions"],
            serde_json::json!({ "direction": "northToSouth", "borderWidth": 12, "borderColor": [255, 0, 255] })
        );
        assert!(written["slides"][1].get("transitionOptions").is_none());
        assert!(
            project
                .set_slide_transition_options(id, 2, options)
                .is_err()
        );
        assert!(project.set_transition_options(id + 1, options).is_err());
        Ok(())
    }

    /// M6.1280: pictures dropped on the slideshow go in where they are dropped, in order; a sound or a missing asset
    /// among them adds nothing.
    #[test]
    fn pictures_are_inserted_at_a_gap() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let id = project.add_slideshow(None)?;
        let mut images = Vec::new();
        for n in 0..5 {
            images.push(project.add_asset(Path::new(&format!("s{n}.png")))?);
        }
        let length = Tick(5000 * 254_016_000);
        let pick = |n: usize| images.get(n).copied().ok_or("image");
        project.add_slide(id, pick(0)?, length)?;
        project.add_slide(id, pick(1)?, length)?;
        assert_eq!(
            project.insert_slides(id, &[pick(2)?, pick(3)?], Some(1), length)?,
            vec![1, 2]
        );
        assert_eq!(
            project.insert_slides(id, &[pick(4)?], None, length)?,
            vec![4]
        );
        assert_eq!(
            project.insert_slides(id, &[pick(4)?], Some(5), length)?,
            vec![5]
        );
        let order: Vec<usize> = project.slideshow(id).map_or_else(Vec::new, |show| {
            show.slides
                .iter()
                .filter_map(|slide| images.iter().position(|image| *image == slide.asset))
                .collect()
        });
        assert_eq!(order, vec![0, 2, 3, 1, 4, 4]);
        let sound = project.add_asset(Path::new("a.wav"))?;
        assert!(
            project
                .insert_slides(id, &[pick(0)?, sound], Some(0), length)
                .is_err()
        );
        assert!(
            project
                .insert_slides(id, &[pick(0)?], Some(7), length)
                .is_err()
        );
        assert!(project.insert_slides(id, &[], None, length).is_err());
        assert_eq!(project.slideshow(id).map(|show| show.slides.len()), Some(6));
        Ok(())
    }

    #[test]
    fn slide_validation() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let image = project.add_asset(Path::new("slide.png"))?;
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let id = project.add_slideshow(Some("Show".to_string()))?;

        assert_eq!(
            project.slideshow(id).ok_or("missing slideshow")?.name,
            "Show"
        );

        assert!(
            project
                .add_slide(99, image, Tick(5000 * 254_016_000))
                .is_err()
        );
        assert!(
            project
                .add_slide(id, AssetId(99), Tick(5000 * 254_016_000))
                .is_err()
        );
        assert!(
            project
                .add_slide(id, video, Tick(5000 * 254_016_000))
                .is_err()
        );
        assert!(project.add_slide(id, image, Tick(0)).is_err());
        assert!(
            project
                .add_slide(id, image, Tick(499 * 254_016_000))
                .is_err()
        );
        assert!(
            project
                .add_slide(id, image, Tick(3600001 * 254_016_000))
                .is_err()
        );
        assert!(
            project
                .add_slide(id, image, Tick(500 * 254_016_000))
                .is_ok()
        );
        assert!(
            project
                .add_slide(id, image, Tick(3600000 * 254_016_000))
                .is_ok()
        );

        Ok(())
    }

    #[test]
    fn max_slides() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let image = project.add_asset(Path::new("slide.png"))?;
        let id = project.add_slideshow(None)?;

        // (M6.1048: 99 before.)
        for _ in 0..super::MAX_SLIDES {
            project.add_slide(id, image, Tick(5000 * 254_016_000))?;
        }

        assert_eq!(
            project
                .slideshow(id)
                .ok_or("missing slideshow")?
                .slides
                .len(),
            2_000
        );
        assert!(
            project
                .add_slide(id, image, Tick(5000 * 254_016_000))
                .is_err()
        );

        Ok(())
    }

    #[test]
    fn add_and_remove_playlist_items() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        let id = project.add_playlist(None)?;

        assert_eq!(
            project.playlist(id).ok_or("missing playlist")?.name,
            // M6.1444: Encore's name (it was "Playlist 1").
            "Untitled Playlist"
        );

        let index = project.add_playlist_item(id, timeline)?;
        assert_eq!(index, 0);

        let playlist = project.playlist(id).ok_or("missing playlist")?;
        assert_eq!(playlist.items.len(), 1);
        assert_eq!(
            playlist.items.first().ok_or("missing item")?,
            &PlaylistItem::Timeline(timeline)
        );

        project.remove_playlist_item(id, 0)?;
        assert!(
            project
                .playlist(id)
                .ok_or("missing playlist")?
                .items
                .is_empty()
        );
        assert!(project.remove_playlist_item(id, 0).is_err());

        Ok(())
    }

    #[test]
    fn playlist_validation() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        let id = project.add_playlist(Some("List".to_string()))?;

        assert_eq!(project.playlist(id).ok_or("missing playlist")?.name, "List");

        assert!(project.add_playlist_item(99, timeline).is_err());
        assert!(project.add_playlist_item(id, TimelineId(99)).is_err());
        assert!(project.add_playlist_item(id, timeline).is_ok());

        Ok(())
    }

    /// Slideshows and chapter playlists are items too; they round-trip through the project file next to the
    /// bare timeline ids of older files, and can be inserted and moved.
    #[test]
    fn playlist_items_of_every_kind() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        let slideshow = project.add_slideshow(None)?;
        let chapter_playlist = project.add_chapter_playlist(timeline, None)?;
        let id = project.add_playlist(None)?;

        project.add_playlist_item(id, timeline)?;
        assert_eq!(
            project.add_playlist_entry(id, PlaylistItem::Slideshow(slideshow), None)?,
            1
        );
        assert_eq!(
            project.add_playlist_entry(
                id,
                PlaylistItem::ChapterPlaylist(chapter_playlist),
                Some(0)
            )?,
            0
        );
        assert!(
            project
                .add_playlist_entry(id, PlaylistItem::Slideshow(999), None)
                .is_err()
        );
        assert!(
            project
                .add_playlist_entry(id, PlaylistItem::Timeline(timeline), Some(9))
                .is_err()
        );
        project.move_playlist_item(id, 0, 2)?;
        assert!(project.move_playlist_item(id, 0, 3).is_err());

        let json = serde_json::to_string(project.playlist(id).ok_or("missing playlist")?)?;
        assert!(json.contains(&format!("\"items\":[{},{{\"slideshow\":{slideshow}}},{{\"chapterPlaylist\":{chapter_playlist}}}]", timeline.0)));
        let back: Playlist = serde_json::from_str(&json)?;
        assert_eq!(
            back.items,
            vec![
                PlaylistItem::Timeline(timeline),
                PlaylistItem::Slideshow(slideshow),
                PlaylistItem::ChapterPlaylist(chapter_playlist),
            ]
        );
        // M6.1274: a chapter link plays the timeline from that chapter (its first chapter is the whole timeline).
        assert_eq!(
            PlaylistItem::from_link(&Link::Timeline {
                id: timeline,
                chapter: 2
            }),
            Some(PlaylistItem::TimelineChapter {
                id: timeline,
                chapter: 2
            })
        );
        assert_eq!(
            PlaylistItem::from_link(&Link::Timeline {
                id: timeline,
                chapter: 0
            }),
            Some(PlaylistItem::Timeline(timeline))
        );
        assert_eq!(PlaylistItem::from_link(&Link::Stop), None);

        // Removing the slideshow or the chapter playlist drops its items.
        project.remove_slideshow(slideshow)?;
        project.remove_chapter_playlist(chapter_playlist)?;
        assert_eq!(
            project.playlist(id).map(|list| list.items.clone()),
            Some(vec![PlaylistItem::Timeline(timeline)])
        );
        Ok(())
    }

    /// M6.1274: an item can play a timeline from a chapter or a chapter playlist from an entry, as Encore's Specify Link
    /// of a playlist's item takes them. Each is its link's, is written as `{"timeline": id, "chapter": n}` /
    /// `{"chapterPlaylist": id, "entry": n}` (a first chapter as the bare id), and is refused for a chapter or an entry
    /// that is not there. It follows its chapter or entry as the timeline's chapters and the list's entries are added,
    /// moved and removed, and goes with it (with what it selects), and with its timeline or list.
    #[test]
    fn an_item_plays_from_a_chapter_or_an_entry_and_follows_it() -> Result<(), Box<dyn Error>> {
        use crate::{LinkStreams, SubtitleDefault};
        use filmcraft_time::TICKS_PER_SECOND;
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        for seconds in [10, 20, 30] {
            let _ = project.add_chapter(timeline, Tick(seconds * TICKS_PER_SECOND), None)?;
        }
        let chapters = project.add_chapter_playlist(timeline, None)?;
        for chapter in [3, 1, 2] {
            let _ = project.add_chapter_playlist_entry(chapters, chapter, None)?;
        }
        let id = project.add_playlist(None)?;
        let chapter = |chapter| PlaylistItem::TimelineChapter {
            id: timeline,
            chapter,
        };
        let entry = |entry| PlaylistItem::ChapterPlaylistEntry {
            id: chapters,
            entry,
        };
        let selects = LinkStreams {
            audio: Some(2),
            subtitle: SubtitleDefault::Off,
        };
        project.add_playlist_entry(id, chapter(2), None)?;
        project.add_playlist_entry_with(id, entry(1), None, selects)?;
        project.add_playlist_entry(id, PlaylistItem::timeline_chapter(timeline, 0), None)?;
        project.add_playlist_entry(id, entry(2), None)?;
        let items = |project: &Project| project.playlist(id).map(|list| list.items.clone());
        assert_eq!(
            items(&project),
            Some(vec![
                chapter(2),
                entry(1),
                PlaylistItem::Timeline(timeline),
                entry(2)
            ])
        );
        assert_eq!(
            chapter(2).link(),
            Link::Timeline {
                id: timeline,
                chapter: 2
            }
        );
        assert_eq!(
            entry(1).link(),
            Link::ChapterPlaylist {
                id: chapters,
                entry: Some(1)
            }
        );
        for item in [chapter(2), entry(1)] {
            assert_eq!(PlaylistItem::from_link(&item.link()), Some(item));
        }
        assert_eq!(entry(1).title(), PlaylistItem::ChapterPlaylist(chapters));
        assert_eq!(
            chapter(2).name_in(&project),
            project.timeline(timeline).map(|t| t.name.clone())
        );
        let json = serde_json::to_string(project.playlist(id).ok_or("playlist")?)?;
        assert!(
            json.contains(&format!(
                "\"items\":[{{\"timeline\":{t},\"chapter\":2}},{{\"chapterPlaylist\":{chapters},\"entry\":1}},{t},\
                 {{\"chapterPlaylist\":{chapters},\"entry\":2}}]",
                t = timeline.0
            )),
            "{json}"
        );
        let back: Playlist = serde_json::from_str(&json)?;
        assert_eq!(Some(back.items), items(&project));
        let zero: Playlist = serde_json::from_str(&format!(
            "{{\"id\":{id},\"name\":\"a\",\"items\":[{{\"timeline\":{},\"chapter\":0}}]}}",
            timeline.0
        ))?;
        assert_eq!(zero.items, vec![PlaylistItem::Timeline(timeline)]);
        // A chapter or an entry that is not there.
        for missing in [
            chapter(4),
            entry(3),
            PlaylistItem::ChapterPlaylistEntry { id: 99, entry: 0 },
        ] {
            assert!(project.add_playlist_entry(id, missing, None).is_err());
        }

        // A chapter added before chapter 2 and an entry before entry 1: they follow.
        let _ = project.add_chapter(timeline, Tick(5 * TICKS_PER_SECOND), None)?;
        let _ = project.add_chapter_playlist_entry(chapters, 0, Some(0))?;
        assert_eq!(
            items(&project),
            Some(vec![
                chapter(3),
                entry(2),
                PlaylistItem::Timeline(timeline),
                entry(3)
            ])
        );
        project.move_chapter_playlist_entry(chapters, 3, 0)?;
        assert_eq!(
            items(&project),
            Some(vec![
                chapter(3),
                entry(3),
                PlaylistItem::Timeline(timeline),
                entry(0)
            ])
        );
        // The entry goes, and its item with it; the next item keeps what it selects.
        project.remove_chapter_playlist_entry(chapters, 0)?;
        let list = project.playlist(id).ok_or("playlist")?;
        assert_eq!(
            list.items,
            vec![chapter(3), entry(2), PlaylistItem::Timeline(timeline)]
        );
        assert_eq!(list.item_streams_of(1), selects);
        // The chapter at 10 s goes: the list's entry of it with its item; the item of the chapter after it follows.
        project.remove_chapter(timeline, 2)?;
        let list = project.playlist(id).ok_or("playlist")?;
        assert_eq!(
            list.items,
            vec![chapter(2), PlaylistItem::Timeline(timeline)]
        );
        assert!(list.item_streams.is_empty());
        // Then that chapter goes, and its item.
        project.remove_chapter(timeline, 2)?;
        assert_eq!(
            items(&project),
            Some(vec![PlaylistItem::Timeline(timeline)])
        );
        // The timeline goes with the items that play it from a chapter, the list with those from an entry.
        project.add_playlist_entry(id, chapter(1), None)?;
        project.add_playlist_entry(id, entry(0), None)?;
        project.remove_chapter_playlist(chapters)?;
        assert_eq!(
            items(&project),
            Some(vec![PlaylistItem::Timeline(timeline), chapter(1)])
        );
        project.remove_timeline(timeline)?;
        assert_eq!(items(&project), Some(Vec::new()));
        Ok(())
    }

    #[test]
    fn max_playlist_items() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(video, None)?;
        let id = project.add_playlist(None)?;

        for _ in 0..99 {
            project.add_playlist_item(id, timeline)?;
        }

        assert_eq!(
            project.playlist(id).ok_or("missing playlist")?.items.len(),
            99
        );
        assert!(project.add_playlist_item(id, timeline).is_err());

        Ok(())
    }

    #[test]
    fn missing_object_accessors() {
        let mut project = Project::default();
        assert!(project.slideshow(99).is_none());
        assert!(project.playlist(99).is_none());
        assert!(project.slideshow_mut(99).is_none());
        assert!(project.playlist_mut(99).is_none());
    }
}

impl Project {
    /// A slide's name: its own, or the picture's when it has none (Encore gives a slide the picture's name and
    /// keeps it when the picture is replaced).
    #[must_use]
    pub fn slide_name(&self, slide: &Slide) -> String {
        let own = slide.name.trim();
        if own.is_empty() {
            self.assets
                .get(&slide.asset)
                .map(|asset| asset.name.trim().to_owned())
                .unwrap_or_default()
        } else {
            own.to_owned()
        }
    }

    /// The subtitle of a slide with Encore's "Create Subtitle": its name and its description, as "Include" says
    /// (the name on the first line). Empty when the slide has no subtitle or nothing to show.
    #[must_use]
    pub fn slide_subtitle_text(&self, slide: &Slide) -> String {
        if !slide.subtitle {
            return String::new();
        }
        let mut lines = Vec::new();
        if !slide.subtitle_without_name {
            lines.push(self.slide_name(slide));
        }
        if slide.subtitle_description {
            lines.push(slide.description.trim().to_owned());
        }
        lines.retain(|line| !line.is_empty());
        lines.join("\n")
    }

    /// A slide's name and description (`None` leaves one as it is).
    pub fn set_slide_text(
        &mut self,
        id: u64,
        index: usize,
        name: Option<String>,
        description: Option<String>,
    ) -> Result<(), ProjectError> {
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        if let Some(name) = name {
            slide.name = name;
        }
        if let Some(description) = description {
            slide.description = description;
        }
        Ok(())
    }

    /// Gives a slideshow its own colour set for its slides' subtitles (`None`, or the colours of the Timeline Default:
    /// back on the project's Timeline Default, M6.1320). M6.1382: on a named set of the project, the colours are the
    /// set's, as a timeline's ([`Project::set_timeline_subtitle_colors`]).
    pub fn set_slideshow_subtitle_colors(
        &mut self,
        id: u64,
        colors: Option<crate::SubtitleColorSet>,
    ) -> Result<(), ProjectError> {
        crate::model::check_subtitle_opacity(colors.as_ref())?;
        let shared = self.timeline_default_colors();
        let slideshow = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?;
        if let (Some(name), Some(set)) = (slideshow.named_subtitle_set().map(str::to_owned), colors)
        {
            self.give_subtitle_set(&name, set);
            return Ok(());
        }
        slideshow.subtitle_color_set_name = None;
        slideshow.subtitle_colors = colors.filter(|set| *set != shared);
        Ok(())
    }

    /// Encore's Highlight of a slide's subtitle: its colour group (from 0).
    pub fn set_slide_subtitle_group(
        &mut self,
        id: u64,
        index: usize,
        group: u8,
    ) -> Result<(), ProjectError> {
        if group >= crate::SubtitleColorSet::GROUPS {
            return Err(ProjectError::Invalid(
                "a colour set has three groups".to_string(),
            ));
        }
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.subtitle_group = group;
        Ok(())
    }

    /// Encore's Stroke and Alignment of a slide's subtitle (`None` leaves one as it is; the alignment is a percentage
    /// from the top, at most 100).
    pub fn set_slide_subtitle_look(
        &mut self,
        id: u64,
        index: usize,
        stroke: Option<SlideStroke>,
        align: Option<u8>,
    ) -> Result<(), ProjectError> {
        if align.is_some_and(|align| align > 100) {
            return Err(ProjectError::Invalid(
                "subtitle alignment is 0 to 100 percent".to_string(),
            ));
        }
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        if let Some(stroke) = stroke {
            slide.subtitle_stroke = stroke;
        }
        if let Some(align) = align {
            slide.subtitle_align = align;
        }
        Ok(())
    }

    /// Encore's "Include" of a slide's subtitle: the name, the description.
    pub fn set_slide_subtitle_parts(
        &mut self,
        id: u64,
        index: usize,
        name: bool,
        description: bool,
    ) -> Result<(), ProjectError> {
        let slide = self
            .slideshows
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?
            .slides
            .get_mut(index)
            .ok_or_else(|| ProjectError::Invalid("slide index out of range".to_string()))?;
        slide.subtitle_without_name = !name;
        slide.subtitle_description = description;
        Ok(())
    }
}

#[cfg(test)]
mod slide_text_tests {
    use crate::model::Project;
    use filmcraft_time::Tick;

    /// Encore: a slide takes the picture's name; "Include" chooses the name and the description.
    #[test]
    fn a_slides_subtitle_is_its_name_and_description() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let dir = std::env::temp_dir();
        let image = project.add_asset(&dir.join("disccraft-slide-text.png"))?;
        let show = project.add_slideshow(None)?;
        let index = project.add_slide(show, image, Tick(filmcraft_time::TICKS_PER_SECOND))?;
        let text = |project: &Project| {
            project
                .slideshow(show)
                .and_then(|show| show.slides.get(index))
                .map(|slide| project.slide_subtitle_text(slide))
                .unwrap_or_default()
        };
        assert_eq!(text(&project), "");
        project.set_slide_subtitle(show, index, true)?;
        assert_eq!(text(&project), "disccraft-slide-text");
        project.set_slide_text(show, index, None, Some("By the sea".to_owned()))?;
        assert_eq!(text(&project), "disccraft-slide-text");
        project.set_slide_subtitle_parts(show, index, true, true)?;
        assert_eq!(text(&project), "disccraft-slide-text\nBy the sea");
        project.set_slide_text(show, index, Some("Beach".to_owned()), None)?;
        project.set_slide_subtitle_parts(show, index, false, true)?;
        assert_eq!(text(&project), "By the sea");
        project.set_slide_subtitle_parts(show, index, false, false)?;
        assert_eq!(text(&project), "");
        // The look: a stroke and a place from the top; more than 100 % is refused.
        project.set_slide_subtitle_look(show, index, Some(crate::SlideStroke::Thick), Some(0))?;
        assert!(
            project
                .set_slide_subtitle_look(show, index, None, Some(101))
                .is_err()
        );
        let slide = project
            .slideshow(show)
            .and_then(|show| show.slides.get(index))
            .ok_or("no slide")?;
        assert_eq!(slide.subtitle_stroke.pixels(), 3);
        assert_eq!(slide.subtitle_align, 0);
        // The show's own colour set: kept when it differs from the default, refused past 100 % opacity.
        let mut colors = crate::SubtitleColorSet::default();
        project.set_slideshow_subtitle_colors(show, Some(colors))?;
        assert!(
            project
                .slideshow(show)
                .ok_or("no show")?
                .subtitle_colors
                .is_none()
        );
        if let Some(group) = colors.groups.first_mut() {
            group.fill.rgb = [255, 0, 0];
        }
        project.set_slideshow_subtitle_colors(show, Some(colors))?;
        assert_eq!(
            project.slideshow(show).ok_or("no show")?.subtitle_colors,
            Some(colors)
        );
        if let Some(group) = colors.groups.first_mut() {
            group.fill.opacity = 101;
        }
        assert!(
            project
                .set_slideshow_subtitle_colors(show, Some(colors))
                .is_err()
        );
        Ok(())
    }

    /// M6.1630 (docs/encore-behavior.md 9.148): as in Encore, a new slide's subtitle sits in the middle (50 %), when
    /// Create Subtitle is turned on too, and whatever the slide before was given; it was at the bottom (100 %). A file
    /// written by the earlier versions is read as it was (`io`'s
    /// a_slide_saved_without_its_alignment_keeps_its_subtitle_at_the_bottom).
    #[test]
    fn a_new_slide_s_subtitle_is_in_the_middle() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let dir = std::env::temp_dir();
        let image = project.add_asset(&dir.join("disccraft-slide-align.png"))?;
        let show = project.add_slideshow(None)?;
        let tick = Tick(filmcraft_time::TICKS_PER_SECOND);
        let first = project.add_slide(show, image, tick)?;
        let align = |project: &Project, index: usize| {
            project
                .slideshow(show)
                .and_then(|show| show.slides.get(index))
                .map(|slide| slide.subtitle_align)
        };
        assert_eq!(align(&project, first), Some(50));
        project.set_slide_subtitle(show, first, true)?;
        assert_eq!(align(&project, first), Some(50));
        project.set_slide_subtitle_look(show, first, None, Some(20))?;
        let second = project.add_slide(show, image, tick)?;
        assert_eq!(align(&project, second), Some(50));
        project.set_slide_subtitle(show, second, true)?;
        assert_eq!(
            (align(&project, first), align(&project, second)),
            (Some(20), Some(50))
        );
        Ok(())
    }
}
