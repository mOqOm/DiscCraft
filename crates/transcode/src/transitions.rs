//! The pictures of the slideshow transitions (M6.1283): Encore CS6's seventeen, drawn from how its DVDs show them
//! (docs/encore-behavior.md 9.65), on the whole frame (with the black at a DVD frame's sides, M6.1279). M6.1286: with
//! Encore's options ([`Options`]): the direction, played in reverse, a border along the edges, soft edges, and where
//! Zoom and Iris Round grow from. The renderer draws a transition's frames from [`placed`] and [`point`] (with
//! [`border_width`] and the soft edges); the preview draws the same parts with [`placed`], [`shapes`] and
//! [`border_bands`], and (M6.1291) the soft edges with [`cover`] and [`feathers`].
//!
//! A transition is `t` of the way through, from 0 (the slide going out) to 1 (the slide coming in), centred on its cut
//! ([`crate::slideshow::Transition`]). Sizes and points are in pixels of the frame, from its top left corner.
//!
//! Sources: the looks are Encore's as its DVDs show them (a black box: the lines of a test grid and the colours of
//! coloured slides measured frame by frame). The maps from a square to four corners and back are the projective and
//! bilinear mappings of P. Heckbert, "Fundamentals of Texture Mapping and Image Warping" (master's thesis, UC Berkeley,
//! 1989, 2.2);
//! shapes are cut to the frame as in I. Sutherland and G. Hodgman, "Reentrant Polygon Clipping" (CACM 17(1), 1974).
//! No other implementation's source was read.

use crate::slideshow::SlideTransition;
use rayon::prelude::*;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2, TAU};

/// Which slide a part of a transition shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The slide going out.
    From,
    /// The slide coming in.
    To,
}

impl Side {
    /// The other slide (M6.1286: a transition played in reverse shows each part of the other one).
    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Side::From => Side::To,
            Side::To => Side::From,
        }
    }
}

/// A slide's whole frame placed in a transition: its corners go to `corners`, the frame between them as `lay` says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Which slide.
    pub side: Side,
    /// Where the frame's top left, top right, bottom right and bottom left corners go.
    pub corners: [[f32; 2]; 4],
    /// How much of what is under it it covers, 0 to 1.
    pub opacity: f32,
    /// M6.1338: how the frame lies between its corners.
    pub lay: Lay,
}

/// How a placed frame ([`Placed`]) lies between its corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lay {
    /// In perspective.
    Perspective,
    /// M6.1338: evenly (its lines across and down each cut in equal parts), as Encore's Tumble Away lays its slide.
    Even,
    /// M6.1347: as Encore's Cube Spin lays its sides: evenly across from its left side to its right one, each line down
    /// as high as one over a depth that goes evenly across too (from one side's height to the other's), so that its
    /// lines across bend.
    Deep,
}

impl Placed {
    /// Where the frame's point `(u, v)` (0 to 1 across and down) goes; `None` when the frame is seen edge on.
    #[must_use]
    pub fn at(&self, (u, v): (f32, f32)) -> Option<[f32; 2]> {
        let [x, y] = Map::of(self)?.apply(f64::from(u), f64::from(v))?;
        // `as` is exact enough for a point on the screen.
        Some([x as f32, y as f32])
    }

    /// Whether the frame is mapped without perspective (a rectangle or a parallelogram): drawn as two triangles.
    #[must_use]
    pub fn is_flat(&self) -> bool {
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = self.corners;
        ((x0 - x1 + x2 - x3).abs() + (y0 - y1 + y2 - y3).abs()) < 1e-3
    }
}

/// A part of a transition drawn over the slide underneath ([`base`]) in the preview: a convex polygon of points of
/// `side`'s frame, drawn where they are or, with `fold`, mirrored across Page Turn's fold ([`Fold::mirror`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Which slide.
    pub side: Side,
    /// The polygon's corners on the slide's frame, in order round it.
    pub points: Vec<[f32; 2]>,
    /// Page Turn's fold, across which the polygon is drawn mirrored.
    pub fold: Option<Fold>,
}

/// Page Turn's fold: the line `y = x + line` on the frame turned so that the page turns from its bottom left corner
/// (M6.1286: Encore's directions turn it from the other corners).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fold {
    /// Where the fold is on the turned frame.
    line: f32,
    /// How the frame is turned: mirrored across (by its width) and down (by its height).
    turn: Mirror,
}

impl Fold {
    /// The point `point` of the frame mirrored across the fold.
    #[must_use]
    pub fn mirror(self, point: [f32; 2]) -> [f32; 2] {
        self.turn
            .apply(fold_point(self.line, self.turn.apply(point)))
    }
}

/// A frame mirrored across (by its width) and down (by its height), each when given.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mirror {
    across: Option<f32>,
    down: Option<f32>,
}

impl Mirror {
    /// The point `[x, y]` mirrored (mirrored again, it is back).
    fn apply(self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            self.across.map_or(x, |width| width - x),
            self.down.map_or(y, |height| height - y),
        ]
    }
}

/// Encore's Direction of a transition (M6.1286): the way it goes, in the order of Encore's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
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

impl Direction {
    /// Its steps across and down: -1, 0 or 1 each.
    fn steps(self) -> (f32, f32) {
        match self {
            Direction::NorthwestToSoutheast => (1.0, 1.0),
            Direction::NorthToSouth => (0.0, 1.0),
            Direction::NortheastToSouthwest => (-1.0, 1.0),
            Direction::EastToWest => (-1.0, 0.0),
            Direction::SoutheastToNorthwest => (-1.0, -1.0),
            Direction::SouthToNorth => (0.0, -1.0),
            Direction::SouthwestToNortheast => (1.0, -1.0),
            Direction::WestToEast => (1.0, 0.0),
        }
    }

    /// How a transition that goes one way across or down goes this way: a slanting one as across, as Encore's Push,
    /// Cross Stretch, Stretch Over and Page Turn do (docs/encore-behavior.md 9.65).
    fn turn(self) -> Turn {
        match self.steps() {
            (0.0, down) if down > 0.0 => Turn::Down,
            (0.0, _) => Turn::Up,
            (across, _) if across < 0.0 => Turn::Left,
            _ => Turn::Right,
        }
    }

    /// Where Clock Wipe's hand starts, turned clockwise from nine o'clock: from the side (or the corner, at 45 degrees
    /// in the frame's pixels; M6.1291: on the screen with a border) the direction comes from.
    fn clock_start(self) -> f32 {
        let eighths = match self {
            Direction::WestToEast => 0.0,
            Direction::NorthwestToSoutheast => 1.0,
            Direction::NorthToSouth => 2.0,
            Direction::NortheastToSouthwest => 3.0,
            Direction::EastToWest => 4.0,
            Direction::SoutheastToNorthwest => 5.0,
            Direction::SouthToNorth => 6.0,
            Direction::SouthwestToNortheast => 7.0,
        };
        eighths * FRAC_PI_4
    }
}

/// How a transition drawn going from the left to the right is turned to go another way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// From the left to the right, as drawn.
    Right,
    /// From the right to the left: mirrored across.
    Left,
    /// From the top down: across and down swapped.
    Down,
    /// From the bottom up: across and down swapped, then mirrored down.
    Up,
}

impl Turn {
    /// The size of the frame it is drawn on, for a frame of `size`.
    fn size(self, (w, h): (f32, f32)) -> (f32, f32) {
        match self {
            Turn::Right | Turn::Left => (w, h),
            Turn::Down | Turn::Up => (h, w),
        }
    }

    /// Where the point `[x, y]` of the frame it is drawn on is on the frame of `size`.
    fn back(self, [x, y]: [f32; 2], (w, h): (f32, f32)) -> [f32; 2] {
        match self {
            Turn::Right => [x, y],
            Turn::Left => [w - x, y],
            Turn::Down => [y, x],
            Turn::Up => [y, h - x],
        }
    }

    /// A frame placed on the frame it is drawn on, placed on the frame of `size`: its corners mapped back, in the order
    /// of the slide's own corners (its picture is not mirrored nor turned).
    fn place(self, layer: Placed, size: (f32, f32)) -> Placed {
        let mapped = layer.corners.map(|corner| self.back(corner, size));
        // Which of the corners drawn each of the slide's own corners (top left, top right, bottom right, bottom left)
        // is.
        let order = match self {
            Turn::Right => [0, 1, 2, 3],
            Turn::Left => [1, 0, 3, 2],
            Turn::Down => [0, 3, 2, 1],
            Turn::Up => [1, 2, 3, 0],
        };
        Placed {
            corners: order.map(|index: usize| mapped.get(index).copied().unwrap_or_default()),
            ..layer
        }
    }

    /// Page Turn turned: the frame mirrored so that its page turns from the bottom left corner (Encore's West to East,
    /// whose bottom left corner turns; North to South turns the top left one, East to West the top right one, South to
    /// North the bottom right one).
    fn page(self, (w, h): (f32, f32)) -> Mirror {
        let (across, down) = match self {
            Turn::Right => (None, None),
            Turn::Down => (None, Some(h)),
            Turn::Left => (Some(w), Some(h)),
            Turn::Up => (Some(w), None),
        };
        Mirror { across, down }
    }
}

/// Encore's Anti-Aliasing of a transition's edges (M6.1286).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntiAliasing {
    /// Hard edges.
    #[default]
    Off,
    /// A little soft.
    Low,
    /// Softer.
    Medium,
    /// The softest.
    High,
}

impl AntiAliasing {
    /// M6.1294: the spread of the blend across an edge from one slide to the other, in [`Look::raster`]'s pixels: `d`
    /// pixels past the edge, the far side shows `1 / (1 + e^(-d / spread))` of the way ([`soft_share`]), an S-shaped
    /// blend. Encore's 1080i Blu-ray, whose pictures its codec does not blur (a hard edge rises in one pixel), shows it
    /// so with the same numbers with a border and without, across upright edges in pixels and across level ones in a
    /// field's lines: 0.365 at Low, 0.48 at Medium, 0.6 at High (the luma's rise from 10 to 90 % is 2.10, 2.53 and 2.90
    /// pixels there; on its bright side Encore's blend has a longer tail, which this leaves out;
    /// docs/encore-behavior.md 9.65). M6.1286 to M6.1292 had blended in a straight line 4, 5 and 8, then 2, 3 and 5
    /// pixels wide, fitted to Encore's DVDs, which its MPEG-2 blurs.
    #[must_use]
    pub fn spread(self) -> f32 {
        match self {
            AntiAliasing::Off => 0.0,
            AntiAliasing::Low => 0.365,
            AntiAliasing::Medium => 0.48,
            AntiAliasing::High => 0.6,
        }
    }

    /// How wide the edge's blend from one slide to the other is drawn, in [`Look::raster`]'s pixels across it (0: hard
    /// edges): M6.1294, [`SOFT_REACH`] spreads on each side.
    #[must_use]
    pub fn softness(self) -> f32 {
        2.0 * SOFT_REACH * self.spread()
    }
}

/// M6.1294: how many of its spreads ([`AntiAliasing::spread`]) a soft edge's blend reaches on each side of the edge:
/// past it less than a quarter of a byte's step is left of the curve.
const SOFT_REACH: f32 = 6.0;

/// M6.1294: how much of the slide beyond an edge shows `distance` past it (in [`Look::raster`]'s pixels; less than 0 on
/// the near side) with a blend `soft` wide ([`AntiAliasing::softness`]): Encore's S-shaped blend
/// ([`AntiAliasing::spread`]), a half on the edge, made to reach none and all of it where the blend ends. A hard edge
/// (`soft` 0 or less) shows it all from the edge on.
#[must_use]
pub fn soft_share(distance: f32, soft: f32) -> f32 {
    if soft.is_nan() || soft <= 0.0 {
        return if distance >= 0.0 { 1.0 } else { 0.0 };
    }
    let half = soft / 2.0;
    let spread = soft / (2.0 * SOFT_REACH);
    let curve = |at: f32| 1.0 / (1.0 + (-at / spread).exp());
    let (low, high) = (curve(-half), curve(half));
    if high - low <= f32::EPSILON {
        return if distance >= 0.0 { 1.0 } else { 0.0 };
    }
    ((curve(distance.clamp(-half, half)) - low) / (high - low)).clamp(0.0, 1.0)
}

/// M6.1294: where across a soft edge's blend `soft` wide ([`soft_share`]) the preview bends it, from the near end of
/// the blend to the far one (its middle, the edge, among them): straight between them, its blend is within a hundredth
/// of the renderer's curve.
#[must_use]
pub fn soft_knots(soft: f32) -> Vec<f32> {
    if soft.is_nan() || soft <= 0.0 {
        return vec![0.0];
    }
    let spread = soft / (2.0 * SOFT_REACH);
    let steps = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, SOFT_REACH];
    let mut knots: Vec<f32> = steps.iter().rev().map(|step| -step * spread).collect();
    knots.push(0.0);
    knots.extend(steps.iter().map(|step| step * spread));
    knots
}

/// Encore's options of a transition (M6.1286), each used only by the kinds whose tab shows it ([`takes`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// Which way it goes.
    pub direction: Direction,
    /// Played backwards with the slides' parts swapped.
    pub reverse: bool,
    /// The width of the band drawn along its edges, in pixels of the frame (0: none).
    pub border_width: f32,
    /// The band's colour.
    pub border_color: [u8; 3],
    /// How soft its edges are.
    pub anti_aliasing: AntiAliasing,
    /// Where Zoom and Iris Round grow from, in pixels of the frame.
    pub position: [f32; 2],
}

impl Options {
    /// Encore's first settings.
    pub const FIRST: Options = Options {
        direction: Direction::WestToEast,
        reverse: false,
        border_width: 0.0,
        border_color: [0, 0, 0],
        anti_aliasing: AntiAliasing::Off,
        position: [0.0, 0.0],
    };
}

impl Default for Options {
    fn default() -> Self {
        Options::FIRST
    }
}

/// Which of Encore's options a kind's Transition tab shows (M6.1286, docs/encore-behavior.md 9.65).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Takes {
    /// Direction.
    pub direction: bool,
    /// Reverse.
    pub reverse: bool,
    /// Border Width, Border Color and Anti-Aliasing.
    pub border: bool,
    /// Position.
    pub position: bool,
}

/// The options `kind`'s tab shows: none for Cross Dissolve, Dip to Black and Stretch Out (nor a cut); Reverse for Gradient
/// Wipe; Direction and Reverse for Page Turn, Cube Spin and Stretch In; Position, the border and Reverse for Zoom and
/// Iris Round; Direction, the border and Reverse for the others.
#[must_use]
pub fn takes(kind: SlideTransition) -> Takes {
    let (direction, border, position) = match kind {
        SlideTransition::None
        | SlideTransition::CrossDissolve
        | SlideTransition::DipToBlack
        | SlideTransition::StretchOut => return Takes::default(),
        SlideTransition::GradientWipe => (false, false, false),
        SlideTransition::PageTurn | SlideTransition::CubeSpin | SlideTransition::StretchIn => {
            (true, false, false)
        }
        SlideTransition::Zoom | SlideTransition::IrisRound => (false, true, true),
        SlideTransition::Wipe
        | SlideTransition::ClockWipe
        | SlideTransition::Push
        | SlideTransition::Slide
        | SlideTransition::CrossStretch
        | SlideTransition::Stretch
        | SlideTransition::StretchOver
        | SlideTransition::TumbleAway => (true, true, false),
    };
    Takes {
        direction,
        reverse: true,
        border,
        position,
    }
}

/// How a transition is drawn: its kind, its options, the shape of the frame's pixels on the screen (width over
/// height: 10/11 on a 4:3 NTSC DVD, 1 on an HD frame), which Iris Round's circle is round in, and the pixels Encore
/// draws a border's band and its soft edges in ([`Look::raster`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Which transition.
    pub kind: SlideTransition,
    /// Its options.
    pub options: Options,
    /// The shape of the frame's pixels.
    pub pixel: f32,
    /// M6.1292: how wide and how high on the screen the pixels are that Encore measures the band of a border
    /// ([`Options::border_width`]) and its soft edges in, in the frame's lines (a line's height on the screen): `[1, 1]`
    /// on a frame drawn whole, `[1, 2]` on a field of a frame drawn field by field ([`raster`]). M6.1329: soft edges
    /// without a border count the frame's pixels across ([`Look::soft_pixels`]).
    pub raster: [f32; 2],
}

/// M6.1292: [`Look::raster`] on a frame drawn whole, or on a field (every other line) when `field`: a line square, a
/// field's twice as high, as Encore draws an interlaced Blu-ray's transitions field by field (a border 12 wide is 24
/// lines high across a level or slanting edge on its 1080i frames, 12 field lines, and 12 pixels across an upright
/// one). M6.1329: a PAL frame's too. M6.1292 had them 576 / 492 lines square there, fitted to a border 12 wide on
/// Encore's PAL DVD; M6.1302 gave the bands their own width ([`band_lines`]), and Encore's PAL SD Blu-ray blends soft
/// edges with the same values as its 1080i one, in the frame's pixels across and the field's lines down
/// (docs/encore-behavior.md 9.83).
#[must_use]
pub fn raster(field: bool) -> [f32; 2] {
    [1.0, if field { 2.0 } else { 1.0 }]
}

impl Look {
    /// `kind` at Encore's first settings on square pixels.
    #[must_use]
    pub fn plain(kind: SlideTransition) -> Self {
        Look {
            kind,
            options: Options::FIRST,
            pixel: 1.0,
            raster: [1.0, 1.0],
        }
    }

    /// M6.1292: [`Look::raster`] (each side a line where it is not a positive number).
    fn raster_lines(&self) -> [f32; 2] {
        self.raster.map(|side| {
            if side.is_finite() && side > 0.0 {
                side
            } else {
                1.0
            }
        })
    }

    /// M6.1292: how far `value` lines on the screen across an edge whose way across is `[across, down]` on the screen
    /// (any length) is in [`Look::raster`]'s pixels: counted down where the edge is nearer level, across where it is
    /// nearer upright (Encore's band is as high along an edge at 45 degrees as along a level one).
    ///
    /// M6.1359: a narrow band ([`Look::band_pixel`]) counts the frame's pixels across (`value` is on the screen).
    fn in_raster(&self, value: f32, [across, down]: [f32; 2]) -> f32 {
        let [wide, high] = self.raster_lines();
        let wide = wide * self.pixel() / self.band_pixel();
        value / (across.abs() * wide).max(down.abs() * high).max(1e-6)
    }

    /// M6.1292: how many of [`Look::raster`]'s pixels one pixel of the frame square to an edge is, the edge's way
    /// across being `[nx, ny]` in the frame's pixels (a unit vector).
    fn raster_per_pixel(&self, [nx, ny]: [f32; 2]) -> f32 {
        let [wide, high] = self.raster_pixels();
        1.0 / (nx.abs() * wide).max(ny.abs() * high).max(1e-6)
    }

    /// M6.1294: how many of [`Look::raster`]'s pixels one pixel of the frame square to an edge without a border is, the
    /// edge's way across being `[nx, ny]` in the frame's pixels (a unit vector): measured square to the edge (a field's
    /// line counts as two of the frame's). M6.1329: in [`Look::soft_pixels`].
    fn raster_square(&self, [nx, ny]: [f32; 2]) -> f32 {
        let [wide, high] = self.soft_pixels();
        1.0 / (nx * wide).hypot(ny * high).max(1e-6)
    }

    /// M6.1329: how wide and how high, in the frame's pixels, the pixels are that soft edges without a border are
    /// measured in: [`Look::raster`]'s, a pixel of the frame across (not a line's width on the screen). Encore's PAL
    /// SD Blu-ray, whose pixels are 1.09 lines wide, blends a Wipe's soft edges with the same values in its pixels
    /// across as in its field's lines down, and as its 1080i one does (docs/encore-behavior.md 9.83).
    fn soft_pixels(&self) -> [f32; 2] {
        self.raster_lines()
    }

    /// M6.1329: the pixels a placed slide's soft edges are measured in, in the frame's pixels: with a border,
    /// [`Look::raster`]'s on the screen (as its band); without one, [`Look::soft_pixels`].
    fn edge_pixels(&self) -> [f32; 2] {
        if border_width(self).is_some() {
            self.raster_pixels()
        } else {
            self.soft_pixels()
        }
    }

    /// M6.1292: how wide and how high [`Look::raster`]'s pixels are in the frame's pixels. M6.1359: a narrow band's
    /// are the frame's pixels across ([`Look::band_pixel`]).
    fn raster_pixels(&self) -> [f32; 2] {
        let [wide, high] = self.raster_lines();
        [wide / self.band_pixel(), high]
    }

    /// M6.1359: the shape of the pixels a border's band is counted in across: the frame's ([`Look::pixel`]), or square
    /// for a narrow band ([`narrow`]), whole pixels of the frame across an upright edge as well (Encore's NTSC DVD
    /// drew a border 3 wide 4 pixels across a West to East Wipe's edge on every frame, and 4 lines down a North to
    /// South one; docs/encore-behavior.md 9.96).
    fn band_pixel(&self) -> f32 {
        if border_width(self).is_some() && narrow(self.options.border_width, self.pixel()) {
            1.0
        } else {
            self.pixel()
        }
    }

    /// Whether it plays in reverse.
    fn reversed(&self) -> bool {
        self.options.reverse && takes(self.kind).reverse
    }

    /// The direction it goes.
    fn direction(&self) -> Direction {
        if takes(self.kind).direction {
            self.options.direction
        } else {
            Direction::WestToEast
        }
    }

    /// Where Zoom and Iris Round grow from.
    fn position(&self) -> [f32; 2] {
        let [x, y] = self.options.position;
        if takes(self.kind).position && x.is_finite() && y.is_finite() {
            [x, y]
        } else {
            [0.0, 0.0]
        }
    }

    /// How wide the blend across its edges is (0: hard edges).
    fn softness(&self) -> f32 {
        if takes(self.kind).border {
            self.options.anti_aliasing.softness()
        } else {
            0.0
        }
    }

    /// The shape of the frame's pixels (1 for one that is not a number).
    fn pixel(&self) -> f32 {
        if self.pixel.is_finite() && self.pixel > 0.0 {
            self.pixel
        } else {
            1.0
        }
    }

    /// `t` in 0..=1 played forward, and whether the parts' slides are swapped.
    fn forward(&self, t: f32) -> (f32, bool) {
        let t = clean(t);
        if self.reversed() {
            (1.0 - t, true)
        } else {
            (t, false)
        }
    }
}

/// The width of the band drawn along a transition's edges, in [`Look::raster`]'s pixels ([`band_lines`]), and its colour,
/// when it has one ([`Options::border_width`]).
#[must_use]
pub fn border_width(look: &Look) -> Option<(f32, [u8; 3])> {
    let width = look.options.border_width;
    (takes(look.kind).border && width.is_finite() && width > 0.0).then(|| {
        let [wide, _] = look.raster_lines();
        (
            band_lines(width, look.pixel()) / wide,
            look.options.border_color,
        )
    })
}

/// M6.1302: up to how many pixels wide a border's band is whole pixels of the frame ([`narrow`]).
const NARROW_BAND: f32 = 5.0;

/// M6.1372: the frame's pixels up to which a narrow border's band is whole pixels of the frame ([`narrow`]): a 4:3
/// frame's (NTSC's 10 / 11, PAL's 1.094), not a 16:9 one's (NTSC's 40 / 33, PAL's 1.459).
const NARROW_PIXEL: f32 = 1.15;

/// M6.1302, M6.1372: whether a border `width` pixels wide is a narrow band, whole pixels of a frame whose pixels are
/// `pixel` as wide as high ([`band_lines`]): up to [`NARROW_BAND`] on a 4:3 frame ([`NARROW_PIXEL`]). Encore's 16:9
/// DVDs, NTSC's and PAL's, drew narrow borders as wide ones, that many pixels on the screen: 3 and 5 as 4 and 8 lines
/// of the 873 across NTSC's frame and 6 and 8 of PAL's 1050, 4 and 8 lines down on NTSC and 6 and 8 on PAL
/// (docs/encore-behavior.md 9.101); on square pixels both are the same.
fn narrow(width: f32, pixel: f32) -> bool {
    width <= NARROW_BAND && pixel < NARROW_PIXEL
}

/// M6.1302: how many lines on the screen (a field's lines on a frame drawn field by field) Encore's band of a border
/// `width` pixels wide is, on a frame whose pixels are `pixel` as wide as high: the width of `width` of the frame's
/// pixels on the screen (`width × pixel` lines), rounded up to an even number of lines, half on each side of the edge,
/// as high across a level edge as wide across an upright one. Its PAL SD Blu-ray (4:3, pixel 1.094) drew borders 8,
/// 12, 16, 24, 32, 48, 64 and 96 as bands of 10, 14, 18, 28, 36, 54, 72 and 106 lines (9.12 to 96.85 pixels across an
/// upright edge, 28 and 54 field lines down for 24 and 48); its NTSC one (pixel 10 / 11) 6, 7, 12, 13, 24, 48 and 96
/// as 6, 8, 12, 12, 22, 44 and 88 lines (6.65 to 96.79 pixels across, 22 and 44 field lines down for 24 and 48):
/// neither 576 / 492 lines a pixel (M6.1292, 112 lines for 96 on PAL) nor `width` lines. A narrow border
/// ([`narrow`]) is whole pixels of the frame, rounded up to an even number: 1 to 5 were 2, 2, 4, 4 and 6 pixels
/// across on NTSC (1, 2 and 4 the same on PAL; M6.1372: 2 to 5 on its PAL DVD 2, 4, 4 and 6), 2 field lines down for
/// 2 on NTSC and 4 for 4 on PAL (here as that many lines both ways).
fn band_lines(width: f32, pixel: f32) -> f32 {
    // Off the next even line by less than a thousandth: a square pixel's shape in f32.
    let even = |lines: f32| 2.0 * (lines / 2.0 - 1e-3).ceil().max(1.0);
    if narrow(width, pixel) {
        even(width)
    } else {
        even(width * pixel)
    }
}

/// M6.1347: how high a Cube Spin's side coming in is at the edge the two sides share (over the frame's height), `t` of
/// the way through for `t` = 0, 0.05, ... 1 (Encore's 1080i Blu-ray: highest a sixth of the way, falling to the frame's
/// height at the end; the side going out is as high there as the one coming in `1 - t` of the way through).
const CUBE_NEAR: [f32; 21] = [
    1.620, 1.625, 1.635, 1.644, 1.634, 1.621, 1.600, 1.579, 1.555, 1.526, 1.494, 1.461, 1.423,
    1.380, 1.335, 1.288, 1.236, 1.181, 1.123, 1.062, 1.0,
];

/// [`CUBE_NEAR`] `t` of the way through, between its steps evenly.
fn cube_near(t: f32) -> f32 {
    if !t.is_finite() {
        return 1.0;
    }
    let at = t.clamp(0.0, 1.0) * 20.0;
    // `as` truncates: the step before, 0 to 20.
    let step = at.floor() as usize;
    let along = at - at.floor();
    let value = |index: usize| CUBE_NEAR.get(index).copied().unwrap_or(1.0);
    value(step) + (value(step + 1) - value(step)) * along
}

/// M6.1338: how much taller than its middle a Tumble Away's nearer edge is (and its farther one shorter), in each quarter
/// of the transition, for a slide seen edge on (Encore's 1080i Blu-ray: about a half in the first quarter, then less as
/// it shrinks; `1 - c` of it for a slide `c` of its width wide).
const TUMBLE_LEAN: [f32; 4] = [0.52, 0.28, 0.13, 0.145];

/// M6.1338: how many frame widths from the frame's left Stretch In's slide (and Stretch Out's) has its right edge at the
/// start: it comes in to the frame's right edge as `7 - 6t` widths, its point `1 - t` of the way across at the frame's
/// left edge (Encore's 1080i Blu-ray, to the pixel; its DVD's stretch, 4.9 at `t` = 0.65, is the same).
const STRETCH_START: f32 = 7.0;

/// How much wider than the frame Stretch Over's slide starts (it narrows to the frame's width as `5 - 4t`).
const STRETCH_OVER_START: f32 = 5.0;

/// M6.1338: how a Gradient Wipe's way from the top left corner to the bottom right one (0 to 1) becomes how far it has
/// to have come: the way to this power (Encore's 1080p Blu-ray's band reaches the middle of the frame 0.62 of the way
/// through, as far a quarter of the way along as 0.38; docs/encore-behavior.md 9.89).
const GRADIENT_CURVE: f32 = 0.7;

/// M6.1338: how much a Gradient Wipe's grain spreads its edge, its smooth noise from -0.5 to 0.5 times this (Encore's
/// spread is 0.043 either side at one point of its way, at most about 0.14).
const GRADIENT_SPREAD: f32 = 0.2;

/// M6.1338: the size of a Gradient Wipe's grain, a share of the frame's width across and of its height down (Encore's
/// grain is as long across a 16:9 frame as down it in those shares, half alike 0.011 of them apart, unlike 0.025).
const GRADIENT_GRAIN: f32 = 0.02;

/// The cells down the frame the preview draws a Gradient Wipe in.
const GRADIENT_CELLS: f32 = 48.0;

/// The steps of the circle the preview draws an Iris Round with (M6.1286: the whole of it, round any point).
const IRIS_STEPS: u16 = 96;

/// `t` in 0..=1 (0 for what is not a number).
fn clean(t: f32) -> f32 {
    if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The corners of the rectangle from `(x0, y0)` to `(x1, y1)`.
fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> [[f32; 2]; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The slides' frames as `look` places them `t` of the way through on a frame of `size`, drawn in order over black;
/// `None` for the transitions drawn by shapes ([`point`], [`shapes`]). M6.1286: in reverse, the forward one's frames
/// `1 - t` of the way through, each the other slide's.
#[must_use]
pub fn placed(look: Look, t: f32, size: (f32, f32)) -> Option<Vec<Placed>> {
    let (t, swapped) = look.forward(t);
    let mut layers = forward_placed(&look, t, size)?;
    if swapped {
        for layer in &mut layers {
            layer.side = layer.side.other();
        }
    }
    Some(layers)
}

/// [`placed`] played forward.
fn forward_placed(look: &Look, t: f32, (w, h): (f32, f32)) -> Option<Vec<Placed>> {
    let whole = rect(0.0, 0.0, w, h);
    let layer = |side, corners, opacity| Placed {
        side,
        corners,
        opacity,
        lay: Lay::Perspective,
    };
    let from = layer(Side::From, whole, 1.0);
    Some(match look.kind {
        SlideTransition::None => vec![layer(Side::To, whole, 1.0)],
        SlideTransition::CrossDissolve => vec![from, layer(Side::To, whole, t)],
        SlideTransition::DipToBlack if t < 0.5 => vec![layer(Side::From, whole, 1.0 - t * 2.0)],
        SlideTransition::DipToBlack => vec![layer(Side::To, whole, t * 2.0 - 1.0)],
        // From the Position (Encore's first is the top left corner), as large as `t` of the frame: its corners go from
        // the Position to the frame's.
        SlideTransition::Zoom => {
            let [px, py] = look.position();
            let corners = rect(
                px + t * (0.0 - px),
                py + t * (0.0 - py),
                px + t * (w - px),
                py + t * (h - py),
            );
            vec![from, layer(Side::To, corners, 1.0)]
        }
        // M6.1286: from any side or corner (Encore's Slide goes every way), a whole number of pixels each way.
        SlideTransition::Slide => {
            let (across, down) = look.direction().steps();
            let x = across * ((w * t).round() - w);
            let y = down * ((h * t).round() - h);
            vec![from, layer(Side::To, rect(x, y, x + w, y + h), 1.0)]
        }
        SlideTransition::Push
        | SlideTransition::CrossStretch
        | SlideTransition::Stretch
        | SlideTransition::StretchIn
        | SlideTransition::StretchOut
        | SlideTransition::StretchOver
        | SlideTransition::TumbleAway => {
            let turn = look.direction().turn();
            one_way(look.kind, t, turn.size((w, h)))
                .into_iter()
                .map(|layer| turn.place(layer, (w, h)))
                .collect()
        }
        // M6.1351: Encore's Cube Spin turns from West to East whatever its Direction (its East to West draws the very
        // same frames: docs/encore-behavior.md 9.93; it had turned the other way).
        SlideTransition::CubeSpin => cube_spin(t, (w, h)),
        SlideTransition::Wipe
        | SlideTransition::GradientWipe
        | SlideTransition::ClockWipe
        | SlideTransition::PageTurn
        | SlideTransition::IrisRound => return None,
    })
}

/// The transitions that go one way, from the left to the right, on a frame of `size` (M6.1286: turned to go the
/// others, [`Turn`]).
fn one_way(kind: SlideTransition, t: f32, (w, h): (f32, f32)) -> Vec<Placed> {
    let whole = rect(0.0, 0.0, w, h);
    let layer = |side, corners, opacity| Placed {
        side,
        corners,
        opacity,
        lay: Lay::Perspective,
    };
    let from = layer(Side::From, whole, 1.0);
    // Where the slide coming in has got to from the left (Encore moves it a whole number of pixels).
    let edge = (w * t).round();
    let (cx, cy) = (w / 2.0, h / 2.0);
    match kind {
        SlideTransition::Push => vec![
            layer(Side::To, rect(edge - w, 0.0, edge, h), 1.0),
            layer(Side::From, rect(edge, 0.0, edge + w, h), 1.0),
        ],
        SlideTransition::CrossStretch => vec![
            layer(Side::To, rect(0.0, 0.0, edge, h), 1.0),
            layer(Side::From, rect(edge, 0.0, w, h), 1.0),
        ],
        SlideTransition::Stretch => vec![from, layer(Side::To, rect(0.0, 0.0, edge, h), 1.0)],
        // Encore's Stretch In and Stretch Out look the same: stretched across, fading in over the first half. M6.1338: its
        // right edge comes in from `STRETCH_START` widths to the frame's right edge, its point `1 - t` of the way across
        // at the frame's left edge (it had been stretched about the middle, `80^(1 - t)` wide).
        SlideTransition::StretchIn | SlideTransition::StretchOut => {
            if t.is_nan() || t <= 0.0 {
                return vec![from];
            }
            let right = w * (STRETCH_START - (STRETCH_START - 1.0) * t);
            let left = -right * (1.0 - t) / t;
            vec![
                from,
                layer(Side::To, rect(left, 0.0, right, h), (t * 2.0).min(1.0)),
            ]
        }
        // A band across the middle `t` of the frame high, narrowing to the frame's width.
        SlideTransition::StretchOver => {
            let wide = STRETCH_OVER_START - (STRETCH_OVER_START - 1.0) * t;
            let half = cy * t;
            vec![
                from,
                layer(
                    Side::To,
                    rect(cx - wide * cx, cy - half, cx + wide * cx, cy + half),
                    1.0,
                ),
            ]
        }
        SlideTransition::TumbleAway => tumble_away(t, (w, h)),
        _ => vec![layer(Side::To, whole, 1.0)],
    }
}

/// Cube Spin: the two slides as two sides of a cube, the slide coming in on the left, the edge they share at `t` of the
/// frame from its left. M6.1347: as Encore's 1080i Blu-ray draws it: the edge they share is the nearest
/// ([`CUBE_NEAR`]), each side is as high as the frame at the frame's edge and laid as [`Lay::Deep`], and each shows
/// only a part of its slide, evenly across: the one coming in from `(1 - t) / 2` of its width to its right side, the
/// one going out from its left side to `1 - t / 2` (the rest past the frame's edge). It had been seen from inside the
/// cube in perspective, the shared edge the farthest.
fn cube_spin(t: f32, (w, h): (f32, f32)) -> Vec<Placed> {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let edge = w * t;
    let cy = h / 2.0;
    let (coming, going) = (cube_near(t), cube_near(1.0 - t));
    // Each side's depth goes evenly across from 1 at the frame's edge to `1 / near` at the shared edge: at its far
    // side (past the frame's edge) it is deeper by as much again for the part of it there.
    let far_in = 1.0 + (1.0 - 1.0 / coming) * (1.0 - t) / (1.0 + t);
    let far_out = 1.0 + (1.0 - 1.0 / going) * t / (2.0 - t);
    let left = -w * t * (1.0 - t) / (1.0 + t);
    let right = edge + 2.0 * w * (1.0 - t) / (2.0 - t);
    let side = |side, [x0, x1]: [f32; 2], [high0, high1]: [f32; 2]| Placed {
        side,
        corners: [
            [x0, cy - cy * high0],
            [x1, cy - cy * high1],
            [x1, cy + cy * high1],
            [x0, cy + cy * high0],
        ],
        opacity: 1.0,
        lay: Lay::Deep,
    };
    vec![
        side(Side::To, [left, edge], [1.0 / far_in, coming]),
        side(Side::From, [edge, right], [going, 1.0 / far_out]),
    ]
}

/// Tumble Away: the slide going out turns once about its upright middle line (its back, mirrored, in the second and
/// third quarters) as it shrinks into the frame's middle (`1 - t` of its size); the slide coming in is behind it.
/// M6.1338: as Encore's 1080i Blu-ray draws it: in each quarter its width goes evenly between the whole and none
/// (`|1 - 4t|` and so on, not as a turn's cosine), it stays in the frame's middle, and its edges' heights lean evenly
/// from its middle's, the nearer one ([`TUMBLE_LEAN`] of a quarter) taller by as much as the farther one is shorter:
/// the right one in the first and third quarters, the left one in the others; the slide is laid evenly across it (its
/// middle in the face's middle), not in perspective. It had turned evenly, in perspective.
fn tumble_away(t: f32, (w, h): (f32, f32)) -> Vec<Placed> {
    let mut layers = vec![Placed {
        side: Side::To,
        corners: rect(0.0, 0.0, w, h),
        opacity: 1.0,
        lay: Lay::Perspective,
    }];
    let scale = 1.0 - t;
    if scale > 0.0 && t >= 0.0 {
        let turned = (t * 4.0).min(3.999_999);
        // `as` truncates: the quarter, 0 to 3.
        let quarter = turned.floor() as usize;
        let along = turned - turned.floor();
        // How wide it is, of its whole width: none edge on, all of it facing.
        let wide = if quarter.is_multiple_of(2) {
            1.0 - along
        } else {
            along
        };
        let lean = TUMBLE_LEAN.get(quarter).copied().unwrap_or(0.0) * (1.0 - wide);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let (left, right) = (cx - cx * scale * wide, cx + cx * scale * wide);
        // The heights of its left and right edges on the frame.
        let (near, far) = (cy * scale * (1.0 + lean), cy * scale * (1.0 - lean));
        let (high_left, high_right) = if quarter.is_multiple_of(2) {
            (far, near)
        } else {
            (near, far)
        };
        let (top_left, top_right, bottom_right, bottom_left) = (
            [left, cy - high_left],
            [right, cy - high_right],
            [right, cy + high_right],
            [left, cy + high_left],
        );
        // Its back (the second and third quarters): its own left edge on the frame's right.
        let corners = if quarter == 1 || quarter == 2 {
            [top_right, top_left, bottom_left, bottom_right]
        } else {
            [top_left, top_right, bottom_right, bottom_left]
        };
        // Encore lays the slide evenly across its face (its middle in the face's middle), not in perspective.
        layers.push(Placed {
            side: Side::From,
            corners,
            opacity: 1.0,
            lay: Lay::Even,
        });
    }
    layers
}

/// Which slide the frame's point `(x, y)` shows `t` of the way through `look` on a frame of `size`, and where on that
/// slide's frame; `None` for the transitions that place the frames ([`placed`]). M6.1286: in reverse, the forward
/// one's `1 - t` of the way through, the other slide.
#[must_use]
pub fn point(look: Look, t: f32, size: (f32, f32), (x, y): (f32, f32)) -> Option<(Side, [f32; 2])> {
    let (t, swapped) = look.forward(t);
    let (side, at) = forward_point(&look, t, size, (x, y))?;
    Some((if swapped { side.other() } else { side }, at))
}

/// [`point`] played forward.
fn forward_point(
    look: &Look,
    t: f32,
    size: (f32, f32),
    (x, y): (f32, f32),
) -> Option<(Side, [f32; 2])> {
    let (w, h) = size;
    let here = [x, y];
    let shows = |to: bool| Some((if to { Side::To } else { Side::From }, here));
    match look.kind {
        SlideTransition::Wipe => shows(wipe_distance(look, t, size, here) > 0.0),
        SlideTransition::GradientWipe => shows(gradient_level(size, (x, y)) < t),
        SlideTransition::ClockWipe => shows(clock_turned(look, size, here) < t * TAU),
        SlideTransition::IrisRound => shows(iris_distance(look, t, size, here) > 0.0),
        SlideTransition::PageTurn => {
            // M6.1286: on the frame mirrored so that its page turns from the bottom left corner.
            let mirror = look.direction().turn().page(size);
            let turned = mirror.apply(here);
            let fold = page_fold(t, size);
            if turned[1] > turned[0] + fold {
                return Some((Side::To, here));
            }
            // The page turned over lies on the other side of the fold, its picture mirrored.
            let [fx, fy] = mirror.apply(fold_point(fold, turned));
            if (0.0..w).contains(&fx) && (0.0..h).contains(&fy) {
                Some((Side::From, [fx, fy]))
            } else {
                Some((Side::From, here))
            }
        }
        _ => None,
    }
}

/// How wide the frame's pixels count where `look`'s edges are drawn (M6.1291): as wide as they are shown when it has
/// a border, for Encore then draws Wipe's slanting edges, Clock Wipe's hands and Iris Round's reach on the screen (on
/// its 4:3 NTSC DVD the slanting edges are at 45 degrees on the screen, not in the pixels); 1 without one, in the
/// frame's pixels as Encore's (docs/encore-behavior.md 9.65).
fn drawn_pixel(look: &Look) -> f32 {
    if border_width(look).is_some() {
        look.pixel()
    } else {
        1.0
    }
}

/// How far the point `here` is from a Wipe's edge `t` of the way through on a frame of `size`, in pixels across the
/// edge: more than 0 on the side of the slide coming in. M6.1286: the edge goes any of Encore's eight ways, slanting
/// ones at 45 degrees in the frame's pixels (from the corner, `x + y` = `t` of the frame's width and height, as
/// Encore's).
///
/// M6.1291: with a border, on the screen ([`drawn_pixel`]): `x p + y` = `t` of `w p + h`, the distance counted in the
/// frame's lines (a pixel `p` of a line across). So the border's band is as many lines high as it is wide across a
/// level or slanting edge, and as wide on the screen across an upright one (1.1 times as many pixels on a 4:3 NTSC
/// DVD), as Encore's: 12 lines down and 13.2 pixels across for 12, at 45 degrees too (not 12 square to the slant).
/// M6.1292: in [`Look::raster`]'s pixels (an HD field's are larger). M6.1294: without a border too, square to the edge
/// ([`Look::raster_square`]), as Encore's soft edges are as wide across a field's lines (M6.1329: in the frame's pixels
/// across).
fn wipe_distance(look: &Look, t: f32, (w, h): (f32, f32), [x, y]: [f32; 2]) -> f32 {
    let (across, down) = look.direction().steps();
    let along = |step: f32, value: f32, whole: f32| {
        if step > 0.0 {
            value
        } else if step < 0.0 {
            whole - value
        } else {
            0.0
        }
    };
    let width = |step: f32, whole: f32| if step == 0.0 { 0.0 } else { whole };
    if border_width(look).is_some() {
        let pixel = look.pixel();
        let way = along(across, x * pixel, w * pixel) + along(down, y, h);
        let lines = (width(across, w * pixel) + width(down, h)) * t - way;
        return look.in_raster(lines, [across, down]);
    }
    let way = along(across, x, w) + along(down, y, h);
    let reach = (width(across, w) + width(down, h)) * t;
    let slant = if across != 0.0 && down != 0.0 {
        SQRT_2
    } else {
        1.0
    };
    // M6.1294: in [`Look::raster`]'s pixels square to the edge (a field's lines across a level one).
    (reach.round() - way) / slant * look.raster_square([across / slant, down / slant])
}

/// The angle (0 to a whole turn) Clock Wipe's hand has to have turned through to reach the point `here`: clockwise
/// from where it starts (M6.1286: the side the direction comes from; nine o'clock at first). M6.1291: on the screen
/// with a border ([`drawn_pixel`]; Encore's then starts at 45 degrees on the screen from a corner and turns evenly on
/// the screen).
fn clock_turned(look: &Look, size: (f32, f32), [x, y]: [f32; 2]) -> f32 {
    let angle = clock_angle(size, drawn_pixel(look), (x, y)) - look.direction().clock_start();
    if angle < 0.0 { angle + TAU } else { angle }
}

/// How far the point `here` is from Clock Wipe's two hands (the one where it started and the one that turns) `t` of
/// the way through on a frame of `size`: more than 0 on the side of the slide coming in; `None` before the hand has
/// turned and after its whole turn.
fn clock_distance(look: &Look, t: f32, size: (f32, f32), here: [f32; 2]) -> Option<f32> {
    let turned = t * TAU;
    if turned <= 0.0 || turned >= TAU {
        return None;
    }
    let (w, h) = size;
    let pixel = drawn_pixel(look);
    let bordered = border_width(look).is_some();
    let (dx, dy) = ((here[0] - w / 2.0) * pixel, here[1] - h / 2.0);
    // A hand at `angle` clockwise from nine o'clock points to (-cos, -sin) from the middle.
    let from_hand = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        let along = -dx * cos - dy * sin;
        if along <= 0.0 {
            dx.hypot(dy)
        } else if bordered {
            // M6.1291: in lines down from a hand nearer level, across one nearer upright (Encore's band is as high
            // along a hand at 45 degrees as along a level one); M6.1292: in [`Look::raster`]'s pixels.
            look.in_raster((dx * sin - dy * cos).abs(), [sin, cos])
        } else {
            // M6.1294: in [`Look::raster`]'s pixels square to the hand.
            (dx * sin - dy * cos).abs() * look.raster_square([sin, -cos])
        }
    };
    let start = look.direction().clock_start();
    let distance = from_hand(start).min(from_hand(start + turned));
    Some(if clock_turned(look, size, here) < turned {
        distance
    } else {
        -distance
    })
}

/// How far an Iris Round's circle reaches `t` of the way through, and the point `here`'s distance from its middle, both
/// in the frame's lines (across, its pixels count as wide as they are shown). M6.1286: round on the screen (Encore's is
/// 1.1 times as wide as high in a 4:3 NTSC DVD's pixels), round the Position.
///
/// M6.1291: at the end it reaches as far as Encore's. With a border, to the corner of the frame farthest from the
/// Position on the screen. Without one, the Position's distance from the middle of the frame across counts in pixels,
/// not as wide as they are shown: the farthest corner's distance across is that and half the frame's width on the
/// screen (down, its distance from the middle and half the height). The two are the same on square pixels (an HD
/// Blu-ray) and for a Position in the middle; they fit Encore's to 2 lines at nine Positions without a border on its
/// NTSC DVD and seven on its PAL one, and at one with a border on each (docs/encore-behavior.md 9.65).
fn iris_reach(look: &Look, t: f32, (w, h): (f32, f32), [x, y]: [f32; 2]) -> (f32, f32) {
    let [px, py] = look.position();
    let pixel = look.pixel();
    let from = |cx: f32, cy: f32| ((cx - px) * pixel).hypot(cy - py);
    let (half_w, half_h) = (w / 2.0, h / 2.0);
    let off = (px - half_w).abs();
    let across = if border_width(look).is_some() {
        (off + half_w) * pixel
    } else {
        off + half_w * pixel
    };
    let far = across.hypot((py - half_h).abs() + half_h);
    (t * far, from(x, y))
}

/// How far the point `here` is inside an Iris Round's circle `t` of the way through (less than 0 outside it), in the
/// frame's lines square to the circle. M6.1291: with a border, in lines down where the circle is nearer level and
/// across where it is nearer upright, as Wipe's and Clock Wipe's: Encore's band is 12 lines high at the circle's top
/// and 13.2 pixels across at its side for 12 on its NTSC DVD, and only about 9 lines square to the circle at 45
/// degrees. M6.1294: without a border, square to the circle in [`Look::raster`]'s pixels.
fn iris_distance(look: &Look, t: f32, size: (f32, f32), here: [f32; 2]) -> f32 {
    let (radius, distance) = iris_reach(look, t, size, here);
    if distance <= 0.0 {
        return radius - distance;
    }
    let [px, py] = look.position();
    let (across, down) = ((here[0] - px) * look.pixel(), here[1] - py);
    if border_width(look).is_none() {
        // M6.1294: in [`Look::raster`]'s pixels square to the circle; M6.1329, the frame's pixels across
        // ([`Look::soft_pixels`]).
        let [wide, high] = look.soft_pixels();
        return (radius - distance) * distance
            / (across * look.pixel() * wide).hypot(down * high).max(1e-6);
    }
    // M6.1292: in [`Look::raster`]'s pixels.
    look.in_raster((radius - distance) * distance, [across, down])
}

/// How far the point `here` is from the edge of `look`'s shapes `t` of the way through, more than 0 on the side that
/// shows the slide coming in: for the soft edges and the border of Wipe, Clock Wipe and Iris Round (M6.1286); `None`
/// for the others and where there is no edge.
fn edge_distance(look: &Look, t: f32, size: (f32, f32), here: [f32; 2]) -> Option<f32> {
    let (t, swapped) = look.forward(t);
    let distance = match look.kind {
        SlideTransition::Wipe => wipe_distance(look, t, size, here),
        SlideTransition::ClockWipe => clock_distance(look, t, size, here)?,
        SlideTransition::IrisRound => iris_distance(look, t, size, here),
        _ => return None,
    };
    Some(if swapped { -distance } else { distance })
}

/// How far a Gradient Wipe has to have come for the point `(x, y)` to show the slide coming in (0 to 1): its way from
/// the top left corner to the bottom right one, spread by grain. M6.1338: as Encore's, the way's level lines straight
/// from corner to corner of the frame's shares (`x / w + y / h`), the way bent ([`GRADIENT_CURVE`]) and the grain of
/// its own noise, fine and even, in the frame's shares ([`GRADIENT_GRAIN`]); the points that it puts past either end
/// turn at the first or the last frame (M6.1283 had blotches as big as a twelfth of the frame, wide apart).
fn gradient_level((w, h): (f32, f32), (x, y): (f32, f32)) -> f32 {
    if w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let (across, down) = (x / w, y / h);
    let way = ((across + down) / 2.0).clamp(0.0, 1.0);
    let grain = value_noise(across / GRADIENT_GRAIN, down / GRADIENT_GRAIN) - 0.5;
    (way.powf(GRADIENT_CURVE) + GRADIENT_SPREAD * grain).clamp(0.0, 1.0)
}

/// Smooth noise (0 to 1) of the point `(x, y)`, one random level at each whole point and smooth between them.
fn value_noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let smooth = |f: f32| f * f * (3.0 - 2.0 * f);
    let (sx, sy) = (smooth(x - left), smooth(y - top));
    // `as` saturates; the corners are whole numbers.
    let (ix, iy) = (left as i64, top as i64);
    let level = |dx: i64, dy: i64| lattice(ix.saturating_add(dx), iy.saturating_add(dy));
    let upper = level(0, 0) + (level(1, 0) - level(0, 0)) * sx;
    let lower = level(0, 1) + (level(1, 1) - level(0, 1)) * sx;
    upper + (lower - upper) * sy
}

/// A random level (0 to 1) for the whole point `(x, y)`, always the same.
fn lattice(x: i64, y: i64) -> f32 {
    // `as` keeps the bits of the coordinates.
    let mut n = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    n ^= n >> 29;
    n = n.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    n ^= n >> 32;
    // 24 bits: exact in f32.
    (n >> 40) as f32 / (1_u32 << 24) as f32
}

/// The angle (0 to a whole turn) a Clock Wipe's hand has to have turned through to reach the point `(x, y)`: from the
/// left of the frame's middle (nine o'clock), clockwise, with the frame's pixels `pixel` wide.
fn clock_angle((w, h): (f32, f32), pixel: f32, (x, y): (f32, f32)) -> f32 {
    let (dx, dy) = ((x - w / 2.0) * pixel, y - h / 2.0);
    let angle = (-dy).atan2(-dx);
    if angle < 0.0 { angle + TAU } else { angle }
}

/// Page Turn's fold `y = x + fold`: it runs at 45 degrees from the bottom left corner at the start to the top right one
/// at the end, at a whole number of pixels.
fn page_fold(t: f32, (w, h): (f32, f32)) -> f32 {
    (h - t * (w + h)).round()
}

/// The point `point` mirrored across Page Turn's fold `y = x + fold`.
#[must_use]
pub fn fold_point(fold: f32, [x, y]: [f32; 2]) -> [f32; 2] {
    [y - fold, x + fold]
}

/// The slide the preview draws whole underneath [`shapes`]: the one going out, or (M6.1286) in reverse the one coming
/// in.
#[must_use]
pub fn base(look: Look) -> Side {
    if look.reversed() {
        Side::To
    } else {
        Side::From
    }
}

/// The parts the preview draws over the slide underneath ([`base`]) for `look` `t` of the way through on a frame of
/// `size`: the transitions drawn by shapes, none for the others ([`placed`]).
#[must_use]
pub fn shapes(look: Look, t: f32, size: (f32, f32)) -> Vec<Shape> {
    let (t, swapped) = look.forward(t);
    let mut shapes = forward_shapes(&look, t, size);
    if swapped {
        for shape in &mut shapes {
            shape.side = shape.side.other();
        }
    }
    shapes
        .into_iter()
        .filter(|shape| shape.points.len() >= 3)
        .collect()
}

/// [`shapes`] played forward.
fn forward_shapes(look: &Look, t: f32, (w, h): (f32, f32)) -> Vec<Shape> {
    let frame = (0.0, 0.0, w, h);
    let to = |points: Vec<[f32; 2]>| Shape {
        side: Side::To,
        points,
        fold: None,
    };
    match look.kind {
        SlideTransition::Wipe => vec![to(keep_side(&rect(0.0, 0.0, w, h), |point| {
            wipe_distance(look, t, (w, h), point)
        }))],
        SlideTransition::IrisRound => {
            let points = iris_outline(look, t, (w, h), 0.0);
            vec![to(clip_to(&points, frame))]
        }
        SlideTransition::ClockWipe => {
            // In wedges of at most a quarter turn (each one convex), long enough to reach past the corners.
            let (cx, cy) = (w / 2.0, h / 2.0);
            let far = 2.0 * (w + h);
            let start = look.direction().clock_start();
            let turned = t * TAU;
            let pixel = drawn_pixel(look);
            let hand = |angle: f32| {
                let angle = start + angle;
                [cx - far * angle.cos() / pixel, cy - far * angle.sin()]
            };
            let mut wedges = Vec::new();
            let mut from = 0.0_f32;
            while from < turned {
                let end = (from + FRAC_PI_2).min(turned);
                wedges.push(to(clip_to(&[[cx, cy], hand(from), hand(end)], frame)));
                from = end;
            }
            wedges
        }
        SlideTransition::PageTurn => {
            let mirror = look.direction().turn().page((w, h));
            let line = page_fold(t, (w, h));
            let turned: Vec<[f32; 2]> = keep_side(&rect(0.0, 0.0, w, h), |[x, y]| y - x - line)
                .into_iter()
                .map(|point| mirror.apply(point))
                .collect();
            vec![
                to(turned.clone()),
                Shape {
                    side: Side::From,
                    points: turned,
                    fold: Some(Fold { line, turn: mirror }),
                },
            ]
        }
        SlideTransition::GradientWipe => gradient_cells(t, (w, h)).into_iter().map(to).collect(),
        _ => Vec::new(),
    }
}

/// The points round an Iris Round's circle `t` of the way through, `grow` farther out (in the frame's lines; M6.1291:
/// with a border, measured as [`iris_distance`] measures).
fn iris_outline(look: &Look, t: f32, size: (f32, f32), grow: f32) -> Vec<[f32; 2]> {
    let [px, py] = look.position();
    let (radius, _) = iris_reach(look, t, size, [px, py]);
    let pixel = look.pixel();
    let bordered = border_width(look).is_some();
    (0..IRIS_STEPS)
        .map(|step| {
            let angle = f32::from(step) / f32::from(IRIS_STEPS) * TAU;
            let (sin, cos) = angle.sin_cos();
            // M6.1292: in [`Look::raster`]'s pixels with a border; M6.1294, square to the circle without one.
            let slant = if bordered {
                1.0 / look.in_raster(1.0, [cos, sin])
            } else {
                // M6.1329: the frame's pixels across ([`Look::soft_pixels`]).
                let [wide, high] = look.soft_pixels();
                (cos * pixel * wide).hypot(sin * high)
            };
            let radius = (radius + grow * slant).max(0.0);
            [px + radius / pixel * cos, py + radius * sin]
        })
        .collect()
}

/// M6.1286: the band of a transition's border ([`border_width`]) `t` of the way through on a frame of `size`, as convex
/// polygons the preview fills with its colour: along the edges of the frame placed last (not those on the frame's
/// sides), along a Wipe's edge and Clock Wipe's two hands, round an Iris Round's circle. None without a border.
/// M6.1291: each point is `[x, y, share]`, how much of the colour covers what is there, straight between the points:
/// all of it at hard edges; with soft edges (Anti-Aliasing) the band comes in strips that blend into the picture as the
/// renderer's does.
#[must_use]
pub fn border_bands(look: Look, t: f32, size: (f32, f32)) -> Vec<Vec<[f32; 3]>> {
    let Some((width, _)) = border_width(&look) else {
        return Vec::new();
    };
    let half = width / 2.0;
    let soft = look.softness();
    // How far across the edge the band reaches, and where its share bends (from none to all of it, or to its most).
    let reach = half + soft / 2.0;
    let cuts = if soft <= 0.0 {
        vec![-half, half]
    } else {
        // M6.1294: where its S-shaped blend bends ([`soft_knots`]), on both sides of the band.
        let mut cuts: Vec<f32> = soft_knots(soft)
            .iter()
            .map(|knot| half - knot)
            .filter(|cut| *cut > 0.0)
            .collect();
        cuts.push(0.0);
        let mirrored: Vec<f32> = cuts.iter().map(|cut| -cut).collect();
        cuts.extend(mirrored);
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        cuts
    };
    // M6.1292: the band's pixels in the frame's pixels; a strip goes on beyond its edge's ends as far as the band
    // reaches in them.
    let raster = look.raster_pixels();
    let ends = reach * raster[0].max(raster[1]);
    let strips = |edge: Edge, per: f32| {
        cuts.windows(2)
            .filter_map(|pair| match pair {
                [near, far] => edge.strip((*near, *far), ends, per),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (w, h) = size;
    let frame = (0.0, 0.0, w, h);
    let bands: Vec<Vec<[f32; 3]>> = if let Some(layers) = placed(look, t, size) {
        layers.last().map_or_else(Vec::new, |top| {
            let edges = inner_edges(top.corners, size);
            edges
                .iter()
                .flat_map(|edge| {
                    // M6.1291: where two edges meet, each strip ends on the line half way between them (as the
                    // renderer takes the nearer edge's band there), so that neither is drawn over the other.
                    let before = edges.iter().find(|other| other.b == edge.a);
                    let after = edges.iter().find(|other| other.a == edge.b);
                    // M6.1292: in [`Look::raster`]'s pixels.
                    let per = edge
                        .way()
                        .map_or(1.0, |(_, [ux, uy])| look.raster_per_pixel([uy, -ux]));
                    strips(*edge, per)
                        .into_iter()
                        .map(move |strip| edge.mitred(strip, (before, after), raster))
                })
                .collect()
        })
    } else {
        let (t, _) = look.forward(t);
        match look.kind {
            SlideTransition::Wipe => {
                let along = |point: [f32; 2]| wipe_distance(&look, t, size, point);
                cuts.windows(2)
                    .filter_map(|pair| match pair {
                        [near, far] => {
                            let beyond =
                                keep_side(&rect(0.0, 0.0, w, h), |point| along(point) - near);
                            let strip = keep_side(&beyond, |point| far - along(point));
                            Some(
                                strip
                                    .into_iter()
                                    .map(|[x, y]| [x, y, along([x, y])])
                                    .collect(),
                            )
                        }
                        _ => None,
                    })
                    .collect()
            }
            SlideTransition::ClockWipe if t > 0.0 && t < 1.0 => {
                let hands = clock_hands(&look, t, size);
                hands
                    .iter()
                    .enumerate()
                    .flat_map(|(index, hand)| {
                        strips(*hand, hand_units(&look, *hand))
                            .into_iter()
                            .map(move |strip| {
                                keep_side(&strip, |[x, y, _]| hand_side(&hands, index, [x, y]))
                            })
                    })
                    .collect()
            }
            SlideTransition::IrisRound => {
                let outlines: Vec<(f32, Vec<[f32; 2]>)> = cuts
                    .iter()
                    .map(|grow| (*grow, iris_outline(&look, t, size, *grow)))
                    .collect();
                outlines
                    .windows(2)
                    .flat_map(|pair| match pair {
                        [(inner_grow, inner), (outer_grow, outer)] => {
                            ring((inner, *inner_grow), (outer, *outer_grow))
                        }
                        _ => Vec::new(),
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    };
    let share = |across: f32| {
        if soft > 0.0 {
            band_share(across.abs(), half, soft)
        } else {
            1.0
        }
    };
    bands
        .into_iter()
        .map(|band| clip_to(&band, frame))
        .filter(|band| band.len() >= 3)
        .map(|band| {
            band.into_iter()
                .map(|[x, y, across]| [x, y, share(across)])
                .collect()
        })
        .collect()
}

/// Clock Wipe's two hands `t` of the way through (played forward) on a frame of `size`: the one where it started and
/// the one that turns, from the frame's middle to past its corners.
fn clock_hands(look: &Look, t: f32, (w, h): (f32, f32)) -> [Edge; 2] {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let far = 2.0 * (w + h);
    let start = look.direction().clock_start();
    let pixel = drawn_pixel(look);
    [start, start + t * TAU].map(|angle| {
        let (sin, cos) = angle.sin_cos();
        Edge {
            a: [cx, cy],
            b: [cx - far * cos / pixel, cy - far * sin],
        }
    })
}

/// M6.1291: how far across Clock Wipe's `hand` one pixel square to it is, in the units its band and soft edges are
/// measured in ([`clock_distance`]): 1 without a border; with one, in lines down from a hand nearer level on the screen
/// and across one nearer upright, the frame's pixels `look.pixel()` wide (M6.1292: in [`Look::raster`]'s pixels).
/// M6.1294: without one, square to the hand in [`Look::raster`]'s pixels.
fn hand_units(look: &Look, hand: Edge) -> f32 {
    match hand.way() {
        Some((_, [ux, uy])) if border_width(look).is_some() => look.raster_per_pixel([uy, -ux]),
        Some((_, [ux, uy])) => look.raster_square([uy, -ux]),
        None => 1.0,
    }
}

/// M6.1291: how far the point `[x, y]` is on the side of hand `index` (0 or 1) of the line through the frame's middle
/// half way between Clock Wipe's two `hands` (more than 0 on its side): the preview's strips along each hand end
/// there, so that neither is drawn over the other where they meet.
fn hand_side(hands: &[Edge; 2], index: usize, [x, y]: [f32; 2]) -> f32 {
    let way = |edge: &Edge| edge.way().map_or([0.0, 0.0], |(_, way)| way);
    let [first, second] = hands;
    let (first_way, second_way) = (way(first), way(second));
    let half = [first_way[0] + second_way[0], first_way[1] + second_way[1]];
    // Hands in a line: the line across them.
    let normal = if half[0].hypot(half[1]) < 1e-3 {
        first_way
    } else {
        [-half[1], half[0]]
    };
    let own = if index == 0 { first_way } else { second_way };
    let side = own[0] * normal[0] + own[1] * normal[1];
    ((x - first.a[0]) * normal[0] + (y - first.a[1]) * normal[1]) * side.signum()
}

/// The quadrilaterals between two of an Iris Round's outlines (the same number of points round), each point with how
/// far out its outline is grown.
fn ring(
    (inner, inner_grow): (&[[f32; 2]], f32),
    (outer, outer_grow): (&[[f32; 2]], f32),
) -> Vec<Vec<[f32; 3]>> {
    let next = |points: &[[f32; 2]], index: usize| {
        points
            .get((index + 1) % points.len().max(1))
            .copied()
            .unwrap_or_default()
    };
    let with = |[x, y]: [f32; 2], grow: f32| [x, y, grow];
    outer
        .iter()
        .zip(inner)
        .enumerate()
        .map(|(index, (out, inside))| {
            vec![
                with(*out, outer_grow),
                with(next(outer, index), outer_grow),
                with(next(inner, index), inner_grow),
                with(*inside, inner_grow),
            ]
        })
        .collect()
}

/// M6.1291: a part of the blend across a transition's soft edges (Anti-Aliasing) that the preview draws over its
/// shapes ([`shapes`]): a convex polygon of `side`'s frame, where it is, each point `[x, y, share]` with how much of
/// `side` shows there (straight between the points), as the renderer blends the two slides.
#[derive(Debug, Clone, PartialEq)]
pub struct Feather {
    /// Which slide it blends in.
    pub side: Side,
    /// Its corners, in order round it.
    pub points: Vec<[f32; 3]>,
}

/// M6.1291: the blend across the soft edges of `look` `t` of the way through on a frame of `size`, for the transitions
/// drawn by shapes that have them (Wipe, Clock Wipe and Iris Round with Anti-Aliasing): on each side of the edge, a
/// band half the blend wide that blends in the slide on the other side, half of it on the edge and none where the
/// blend ends (M6.1294: in strips between the places its S-shaped blend bends, [`soft_knots`]). Over the hard shapes
/// they make the renderer's blend (but where Clock Wipe's two hands meet, each hand's as if alone). None without soft
/// edges.
#[must_use]
pub fn feathers(look: Look, t: f32, size: (f32, f32)) -> Vec<Feather> {
    let soft = look.softness();
    if soft <= 0.0 || !soft.is_finite() {
        return Vec::new();
    }
    // M6.1294: bands between the places its S-shaped blend bends, the edge among them ([`soft_knots`]).
    let knots = soft_knots(soft);
    let (forward, _) = look.forward(t);
    let (w, h) = size;
    // Each band with how far across the edge each of its points is.
    let bands: Vec<Vec<[f32; 3]>> = match look.kind {
        SlideTransition::Wipe => {
            let along = |point: [f32; 2]| wipe_distance(&look, forward, size, point);
            let whole = rect(0.0, 0.0, w, h);
            knots
                .windows(2)
                .filter_map(|pair| match pair {
                    [near, far] => {
                        let beyond = keep_side(&whole, |point| along(point) - near);
                        let band = keep_side(&beyond, |point| far - along(point));
                        Some(
                            band.into_iter()
                                .map(|[x, y]| [x, y, along([x, y])])
                                .collect(),
                        )
                    }
                    _ => None,
                })
                .collect()
        }
        SlideTransition::ClockWipe if forward > 0.0 && forward < 1.0 => {
            let hands = clock_hands(&look, forward, size);
            hands
                .iter()
                .enumerate()
                .flat_map(|(index, hand)| {
                    let per = hand_units(&look, *hand);
                    knots
                        .windows(2)
                        .filter_map(|pair| match pair {
                            [near, far] => hand.strip((*near, *far), 0.0, per),
                            _ => None,
                        })
                        .map(|strip| {
                            keep_side(&strip, |[x, y, _]| hand_side(&hands, index, [x, y]))
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        SlideTransition::IrisRound => {
            let outlines: Vec<(f32, Vec<[f32; 2]>)> = knots
                .iter()
                .map(|grow| (*grow, iris_outline(&look, forward, size, *grow)))
                .collect();
            outlines
                .windows(2)
                .flat_map(|pair| match pair {
                    [(inner_grow, inner), (outer_grow, outer)] => {
                        ring((inner, *inner_grow), (outer, *outer_grow))
                    }
                    _ => Vec::new(),
                })
                .collect()
        }
        _ => return Vec::new(),
    };
    bands
        .into_iter()
        .filter_map(|band| {
            let band = clip_to(&band, (0.0, 0.0, w, h));
            // `as` is exact for a few points.
            let count = band.len() as f32;
            if count < 3.0 {
                return None;
            }
            let (sum_x, sum_y) = band
                .iter()
                .fold((0.0, 0.0), |(x, y), point| (x + point[0], y + point[1]));
            // The shapes show the slide coming in where the edge is behind; the band blends in the other one.
            let side = if edge_distance(&look, t, size, [sum_x / count, sum_y / count])? > 0.0 {
                Side::From
            } else {
                Side::To
            };
            // M6.1294: Encore's S-shaped blend.
            let points = band
                .into_iter()
                .map(|[x, y, across]| [x, y, soft_share(-across.abs(), soft)])
                .collect();
            Some(Feather { side, points })
        })
        .collect()
}

/// A straight edge of a placed frame, from `a` to `b`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Edge {
    a: [f32; 2],
    b: [f32; 2],
}

impl Edge {
    /// Its length and its direction (a unit vector); `None` for an edge of no length.
    fn way(self) -> Option<(f32, [f32; 2])> {
        let (dx, dy) = (self.b[0] - self.a[0], self.b[1] - self.a[1]);
        let length = dx.hypot(dy);
        (length.is_finite() && length > 1e-6).then(|| (length, [dx / length, dy / length]))
    }

    /// How far the point `[x, y]` is outside the band `half` wide on each side of the edge with square ends, as the
    /// farthest of how far it is from the edge's line and beyond its ends (0 or less on the edge). M6.1292: in pixels
    /// `raster` wide and high (in the frame's pixels; [`Look::raster`]), each distance counted down where it is
    /// nearer upright and across where it is nearer level, as Encore's band along Zoom's frame is 13.2 pixels across
    /// its upright edge and 12 lines down across its level one for 12 on its NTSC DVD.
    fn reach(self, [x, y]: [f32; 2], [wide, high]: [f32; 2]) -> Option<f32> {
        let (length, [ux, uy]) = self.way()?;
        let (px, py) = (x - self.a[0], y - self.a[1]);
        let along = px * ux + py * uy;
        let across = (px * uy - py * ux).abs();
        let per_across = (uy.abs() * wide).max(ux.abs() * high).max(1e-6);
        let per_along = (ux.abs() * wide).max(uy.abs() * high).max(1e-6);
        Some((across / per_across).max((-along).max(along - length) / per_along))
    }

    /// M6.1291: `strip` (one of its strips, going on beyond its ends) cut where it meets the edge `before` it and the
    /// edge `after` it, on the line half way between the two edges' directions. M6.1292: in pixels `raster` wide and
    /// high (in the frame's pixels), where [`Edge::reach`] counts them.
    fn mitred(
        self,
        strip: Vec<[f32; 3]>,
        (before, after): (Option<&Edge>, Option<&Edge>),
        [wide, high]: [f32; 2],
    ) -> Vec<[f32; 3]> {
        // An edge's way in the raster's pixels (a unit vector).
        let way = |edge: &Edge| {
            let (_, [ux, uy]) = edge.way()?;
            let (rx, ry) = (ux / wide.max(1e-6), uy / high.max(1e-6));
            let length = rx.hypot(ry);
            (length > 1e-6).then(|| [rx / length, ry / length])
        };
        let Some([ux, uy]) = way(&self) else {
            return strip;
        };
        let cut =
            |strip: Vec<[f32; 3]>, corner: [f32; 2], other: Option<&Edge>, keep: f32| match other
                .and_then(way)
            {
                Some([vx, vy]) => keep_side(&strip, |[x, y, _]| {
                    keep * ((x - corner[0]) / wide.max(1e-6) * (ux + vx)
                        + (y - corner[1]) / high.max(1e-6) * (uy + vy))
                }),
                None => strip,
            };
        let strip = cut(strip, self.a, before, 1.0);
        cut(strip, self.b, after, -1.0)
    }

    /// M6.1291: the strip between `near` and `far` across it (more than 0 on one side, less on the other; `per` of
    /// them a pixel), going on `ends` pixels beyond each end, as a polygon; each point's third number is how far across
    /// it is.
    fn strip(self, (near, far): (f32, f32), ends: f32, per: f32) -> Option<Vec<[f32; 3]>> {
        let (_, [ux, uy]) = self.way()?;
        let (nx, ny) = (uy / per, -ux / per);
        let (ex, ey) = (ux * ends, uy * ends);
        let [ax, ay] = self.a;
        let [bx, by] = self.b;
        let at = |[x, y]: [f32; 2], across: f32| [x + nx * across, y + ny * across, across];
        Some(vec![
            at([ax - ex, ay - ey], near),
            at([bx + ex, by + ey], near),
            at([bx + ex, by + ey], far),
            at([ax - ex, ay - ey], far),
        ])
    }
}

/// The edges of a placed frame's `corners` that lie inside a frame of `size`: those on its sides or beyond them have
/// neither a border nor a soft edge (M6.1286: Encore's Zoom from the top left corner has its border on the right and
/// the bottom only).
fn inner_edges(corners: [[f32; 2]; 4], (w, h): (f32, f32)) -> Vec<Edge> {
    const NEAR: f32 = 0.5;
    let outside = |a: [f32; 2], b: [f32; 2]| {
        (a[0] <= NEAR && b[0] <= NEAR)
            || (a[0] >= w - NEAR && b[0] >= w - NEAR)
            || (a[1] <= NEAR && b[1] <= NEAR)
            || (a[1] >= h - NEAR && b[1] >= h - NEAR)
    };
    let next = corners.iter().cycle().skip(1);
    corners
        .iter()
        .zip(next)
        .filter(|(a, b)| !outside(**a, **b))
        .map(|(a, b)| Edge { a: *a, b: *b })
        .collect()
}

/// A Gradient Wipe in cells, each row's run of cells that show the slide coming in as one rectangle.
fn gradient_cells(t: f32, (w, h): (f32, f32)) -> Vec<Vec<[f32; 2]>> {
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let cell = h / GRADIENT_CELLS;
    // `as` saturates; a few dozen cells.
    let (across, down) = ((w / cell).ceil() as u32, GRADIENT_CELLS as u32);
    let mut cells = Vec::new();
    for row in 0..down {
        let (top, bottom) = (row as f32 * cell, ((row + 1) as f32 * cell).min(h));
        let mut run: Option<f32> = None;
        for column in 0..=across {
            let left = column as f32 * cell;
            let centre = ((left + cell / 2.0).min(w), (top + bottom) / 2.0);
            let shows = column < across && gradient_level((w, h), centre) < t;
            match (shows, run) {
                (true, None) => run = Some(left),
                (false, Some(start)) => {
                    cells.push(rect(start, top, left.min(w), bottom).to_vec());
                    run = None;
                }
                _ => {}
            }
        }
    }
    cells
}

/// The convex polygon `points` cut to the rectangle `(x0, y0, x1, y1)`: each point's first two numbers are where it
/// is (M6.1291: any more, such as a share of a soft edge, are carried along, straight between the points).
#[must_use]
pub fn clip_to<const N: usize>(
    points: &[[f32; N]],
    (x0, y0, x1, y1): (f32, f32, f32, f32),
) -> Vec<[f32; N]> {
    let x = |point: [f32; N]| point.first().copied().unwrap_or(0.0);
    let y = |point: [f32; N]| point.get(1).copied().unwrap_or(0.0);
    let points = keep_side(points, |point| x(point) - x0);
    let points = keep_side(&points, |point| x1 - x(point));
    let points = keep_side(&points, |point| y(point) - y0);
    keep_side(&points, |point| y1 - y(point))
}

/// The part of the polygon `points` where `side` is not negative (Sutherland and Hodgman's clipping, one edge); a
/// point made on the edge has each of its numbers straight between its neighbours'.
fn keep_side<const N: usize>(points: &[[f32; N]], side: impl Fn([f32; N]) -> f32) -> Vec<[f32; N]> {
    let mut kept = Vec::with_capacity(points.len().saturating_add(2));
    let next = points.iter().cycle().skip(1);
    for (here, there) in points.iter().zip(next) {
        let (a, b) = (side(*here), side(*there));
        if a >= 0.0 {
            kept.push(*here);
        }
        if (a >= 0.0) != (b >= 0.0) {
            let share = a / (a - b);
            let mut cut = *here;
            for (value, (from, to)) in cut.iter_mut().zip(here.iter().zip(there)) {
                *value = from + (to - from) * share;
            }
            kept.push(cut);
        }
    }
    kept
}

/// M6.1366: how much of the pixel whose top left corner is `corner` a bordered Wipe's band `band` wide covers `t` of the
/// way through, as Encore draws a band across a level or upright edge on a DVD (docs/encore-behavior.md 9.99): in a
/// raster along the way the Wipe goes, the frame's lines down (480 on NTSC), and across the frame's width on the screen
/// in lines (655 for NTSC's 720 pixels of 10/11, 873 at 16:9; a narrow band [`narrow`] the frame's pixels), its
/// edge steps to the raster's whole lines (the last one `t` of the way across or less) and the band covers as many of
/// them as it is wide, half on each side.
///
/// M6.1372 (9.101): a pixel of the frame takes the raster at its middle, between the middles of the two lines there in
/// a straight line (Encore's NTSC DVD and SD Blu-ray within 0.01 of that, 0.03 of each pixel's share of the lines,
/// which M6.1366 drew). With Anti-Aliasing each line of the raster is as much in the band as Encore's table for the
/// level says at its distance from the band's two ends ([`band_line`]): a level edge's lines are exactly the table's,
/// an upright one's are taken between them as above. Encore's SD Blu-ray, drawn field by field ([`raster`]), steps its
/// bands so too, a field at a time, the lines down being the field's (240 on NTSC: a border 7 wide 8 field lines).
/// Before the Wipe starts (`t` 0) there is no band. Its PAL DVD too (788 lines across a 4:3 frame, 1050 at 16:9, 576
/// down), and its 720p59.94 Blu-ray on its square pixels (1280 across, 720 down). The last whole line is Encore's floor
/// of the place in double precision, `t` a fraction of whole frames: 35 frames of 50 into a PAL Wipe its edge was on
/// the 720 pixels' line 503, not 504 (0.7 a hair less in double), 45 frames in on line 648. `bright` is whether the
/// band is brighter than what it covers (the table's long tail is on the bright side). `None` for another transition
/// or a slanting edge (not measured: those keep [`band_share`]).
fn stepped_band(
    look: &Look,
    t: f32,
    (w, h): (f32, f32),
    [x, y]: [f32; 2],
    (band, bright): (f32, bool),
) -> Option<f32> {
    let [wide, high] = look.raster_lines();
    if look.kind != SlideTransition::Wipe || wide != 1.0 || (high != 1.0 && high != 2.0) {
        return None;
    }
    let (across, down) = look.direction().steps();
    // The pixel's place along the way the Wipe goes and the raster's lines there: down, a field's line is two of the
    // frame's (each of them the whole line).
    let (step, at, length, lines) = match (across != 0.0, down != 0.0) {
        (true, false) => {
            let lines = if look.band_pixel() == 1.0 {
                w
            } else {
                (w * look.pixel()).round()
            };
            (across, x, w, lines)
        }
        (false, true) => {
            let field_lines = (h / high).floor();
            (down, (y / high).floor(), field_lines, field_lines)
        }
        _ => return None,
    };
    if length < 1.0 || lines < 1.0 {
        return None;
    }
    // Encore's first moment of a Wipe is the slide going out as it is.
    if t.is_nan() || t <= 0.0 {
        return Some(0.0);
    }
    let (t, _) = look.forward(t);
    // `t` back to the fraction of frames it was in double precision (to a millionth, far finer than a frame), as
    // Encore floors it; `as` is exact for a line of the frame.
    let t = (f64::from(t) * 1e6).round() / 1e6;
    let edge = (f64::from(lines) * t).floor() as f32;
    let scale = lines / length;
    // The pixel's middle along the way the Wipe goes, in the raster's lines from where it starts.
    let from = if step > 0.0 { at } else { length - at - 1.0 };
    let middle = (from + 0.5) * scale - 0.5;
    let first = middle.floor();
    let part = middle - first;
    let half = (band / 2.0).round();
    let ends = (edge - half, edge + half);
    let level = look.options.anti_aliasing;
    let share = |line: f32| band_line(level, line, ends, bright);
    Some((share(first) * (1.0 - part) + share(first + 1.0) * part).clamp(0.0, 1.0))
}

/// M6.1372: how much of the raster's line `line` (from 0) a stepped band from line `start` to before `end` covers with
/// Encore's Anti-Aliasing `level` ([`edge_table`]): the least of its two ends' shares, each from the line's distance
/// past that end, the bright side being outside the band or (`bright`) in it.
fn band_line(level: AntiAliasing, line: f32, (start, end): (f32, f32), bright: bool) -> f32 {
    // Lines outside the band past each end: 1 for the first line out, 0 for the last line in.
    let past = |out: f32| {
        // `as` saturates; whole lines.
        let out = out.clamp(-64.0, 64.0) as i32;
        if bright {
            edge_table(level, 1 - out)
        } else {
            1.0 - edge_table(level, out)
        }
    };
    past(start - line).min(past(line - end + 1.0))
}

/// M6.1372: Encore's Anti-Aliasing across an edge at a line's border (docs/encore-behavior.md 9.65, measured on its
/// 1080i Blu-ray, the same on its DVD's bands, 9.101): how far from the dark side to the bright one (0 to 1, the luma's
/// 0 to 219 steps) the line `k` lines onto the bright side is (1 the first line there, 0 the last line on the dark
/// side, less further on it). Off is a hard edge.
fn edge_table(level: AntiAliasing, k: i32) -> f32 {
    let (dark, steps): (i32, &[u8]) = match level {
        AntiAliasing::Off => (0, &[0, 219]),
        AntiAliasing::Low => (-1, &[3, 44, 174, 215]),
        AntiAliasing::Medium => (-2, &[0, 10, 55, 162, 206, 217, 218]),
        AntiAliasing::High => (-3, &[0, 3, 17, 63, 153, 197, 212, 216, 217, 218, 218]),
    };
    let index = k.saturating_sub(dark);
    if index < 0 {
        return 0.0;
    }
    usize::try_from(index)
        .ok()
        .and_then(|index| steps.get(index))
        .map_or(1.0, |step| f32::from(*step) / 219.0)
}

/// How much of a pixel `reach` pixels outside a band `half` wide on each side is in it: all of it or none, or with
/// `soft` edges (M6.1286, Anti-Aliasing) a share across a blend that wide.
fn band_share(reach: f32, half: f32, soft: f32) -> f32 {
    if soft > 0.0 {
        // M6.1294: Encore's S-shaped blend.
        soft_share(half - reach, soft)
    } else if reach < half {
        1.0
    } else {
        0.0
    }
}

/// M6.1430: the fewest rows of a frame one thread draws at a time.
const ROWS: usize = 8;

/// `pixel` (3 bytes) mixed `share` of the way to `colour`, rounded to bytes.
fn mix_into(pixel: &mut [u8], colour: [f64; 3], share: f64) {
    for (old, new) in pixel.iter_mut().zip(colour) {
        let mixed = f64::from(*old) * (1.0 - share) + new * share;
        // `as` cuts off what is after the point and saturates: rounded to a byte. (M6.1430: `floor` was a call for each.)
        *old = (mixed + 0.5) as u8;
    }
}

/// M6.1372: the luma of an RGB colour (BT.601's weights; only to tell which of two colours is brighter).
fn luma([r, g, b]: [f64; 3]) -> f64 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// M6.1372: [`luma`] of the RGB pixel at the start of `pixel` (0 for one that is not there).
fn luma_of(pixel: &[u8]) -> f64 {
    match pixel {
        [r, g, b, ..] => luma([f64::from(*r), f64::from(*g), f64::from(*b)]),
        _ => 0.0,
    }
}

/// One frame of `look` from the frame `from` to the frame `to` (RGB, `size` pixels), `t` of the way through, for the
/// transitions besides a cut, Cross Dissolve, Dip to Black and a Wipe at Encore's first settings (the renderer's
/// own). M6.1286: with the options' soft edges and border. M6.1430: its rows on the threads of the caller's pool: on one
/// thread a 1080 frame took up to a quarter of a second, and the Monitor showed four pictures a second.
pub(crate) fn frame(
    look: Look,
    from: &[u8],
    to: &[u8],
    t: f32,
    (width, height): (usize, usize),
) -> Vec<u8> {
    // `as` is exact for a frame's size.
    let size = (width as f32, height as f32);
    let length = width.saturating_mul(height).saturating_mul(3);
    let picture = |side: Side| match side {
        Side::From => from,
        Side::To => to,
    };
    let soft = look.softness();
    let border = border_width(&look);
    if let Some(layers) = placed(look, t, size) {
        let mut out = vec![0_u8; length];
        for layer in &layers {
            draw_placed(
                &mut out,
                picture(layer.side),
                (width, height),
                layer,
                (soft, look.edge_pixels()),
            );
        }
        if let (Some(border), Some(top)) = (border, layers.last()) {
            let edges = inner_edges(top.corners, size);
            draw_border(
                &mut out,
                (width, height),
                &edges,
                (border, soft),
                look.raster_pixels(),
            );
        }
        return out;
    }
    let sample = |side: Side, [px, py]: [f32; 2]| {
        // `as` saturates; inside the frame.
        let (px, py) = (
            (px.max(0.0) as usize).min(width.saturating_sub(1)),
            (py.max(0.0) as usize).min(height.saturating_sub(1)),
        );
        let at = py
            .saturating_mul(width)
            .saturating_add(px)
            .saturating_mul(3);
        picture(side)
            .get(at..at.saturating_add(3))
            .unwrap_or(&[0, 0, 0])
    };
    let edged = soft > 0.0 || border.is_some();
    let mut out = vec![0_u8; length];
    let draw = |(y, row): (usize, &mut [u8])| {
        for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            // The middle of the pixel.
            let centre = [x as f32 + 0.5, y as f32 + 0.5];
            let (side, at) =
                point(look, t, size, (centre[0], centre[1])).unwrap_or((Side::To, centre));
            for (new, shown) in pixel.iter_mut().zip(sample(side, at)) {
                *new = *shown;
            }
            if !edged {
                continue;
            }
            let Some(distance) = edge_distance(&look, t, size, centre) else {
                continue;
            };
            // M6.1286: across a soft edge the two slides blend (Wipe, Clock Wipe and Iris Round show both where they are).
            if soft > 0.0 && distance.abs() < soft / 2.0 {
                // M6.1294: Encore's S-shaped blend.
                let share = f64::from(soft_share(distance, soft));
                for (old, from) in pixel.iter_mut().zip(sample(Side::From, centre)) {
                    *old = *from;
                }
                let mut colour = [0.0; 3];
                for (new, to) in colour.iter_mut().zip(sample(Side::To, centre)) {
                    *new = f64::from(*to);
                }
                mix_into(pixel, colour, share);
            }
            if let Some((band, colour)) = border {
                // `as` is exact for a frame's size.
                // M6.1372: whether the band is brighter than the slide it covers here.
                let bright = luma(colour.map(f64::from)) > luma_of(pixel);
                let share = stepped_band(&look, t, size, [x as f32, y as f32], (band, bright))
                    .unwrap_or_else(|| band_share(distance.abs(), band / 2.0, soft));
                if share > 0.0 {
                    mix_into(pixel, colour.map(f64::from), f64::from(share));
                }
            }
        }
    };
    out.par_chunks_mut(width.saturating_mul(3).max(1))
        .with_min_len(ROWS)
        .enumerate()
        .for_each(draw);
    out
}

/// M6.1286: draws the border of `colour`, `width` wide, along `edges` into `out` (RGB, `size` pixels), with `soft`
/// edges: once over each pixel, as much as the nearest edge's band covers it. M6.1292: both counted in pixels `raster`
/// wide and high (in the frame's pixels, [`Edge::reach`]).
fn draw_border(
    out: &mut [u8],
    (width, height): (usize, usize),
    edges: &[Edge],
    ((band, colour), soft): ((f32, [u8; 3]), f32),
    raster: [f32; 2],
) {
    let half = band / 2.0;
    let reach = (half + soft / 2.0 + 1.0) * raster[0].max(raster[1]).max(1.0);
    let ends = edges.iter().flat_map(|edge| [edge.a, edge.b]);
    let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for [x, y] in ends {
        low = [low[0].min(x), low[1].min(y)];
        high = [high[0].max(x), high[1].max(y)];
    }
    // `as` saturates; inside the frame.
    let span = |low: f32, high: f32, most: usize| {
        let low = ((low - reach).floor().max(0.0) as usize).min(most);
        let high = ((high + reach).ceil().max(0.0) as usize).min(most);
        low..high
    };
    let colour = colour.map(f64::from);
    let (columns, rows) = (span(low[0], high[0], width), span(low[1], high[1], height));
    let draw = |(y, row): (usize, &mut [u8])| {
        for x in columns.clone() {
            let centre = [x as f32 + 0.5, y as f32 + 0.5];
            let nearest = edges
                .iter()
                .filter_map(|edge| edge.reach(centre, raster))
                .fold(f32::INFINITY, f32::min);
            let share = band_share(nearest, half, soft);
            if share <= 0.0 {
                continue;
            }
            let at = x.saturating_mul(3);
            if let Some(pixel) = row.get_mut(at..at.saturating_add(3)) {
                mix_into(pixel, colour, f64::from(share));
            }
        }
    };
    out.par_chunks_mut(width.saturating_mul(3).max(1))
        .enumerate()
        .skip(rows.start)
        .take(rows.len())
        .with_min_len(ROWS)
        .for_each(draw);
}

/// Draws the frame `picture` (RGB, `size` pixels) into `out` where `layer` places it; M6.1286: with `soft` edges where
/// it lies inside the frame ([`inner_edges`]), M6.1294 in pixels `raster` wide and high (in the frame's pixels).
fn draw_placed(
    out: &mut [u8],
    picture: &[u8],
    (width, height): (usize, usize),
    layer: &Placed,
    (soft, raster): (f32, [f32; 2]),
) {
    let opacity = f64::from(clean(layer.opacity));
    if opacity <= 0.0 {
        return;
    }
    // `as` is exact for a frame's size.
    let size = (width as f32, height as f32);
    // M6.1430: a whole picture where it is (the slide under the moving one) is that picture, pixel for pixel.
    if opacity >= 1.0
        && layer.corners == rect(0.0, 0.0, size.0, size.1)
        && picture.len() == out.len()
    {
        out.copy_from_slice(picture);
        return;
    }
    let Some(inverse) = Map::of(layer).and_then(Map::inverse) else {
        return;
    };
    let cover = (soft > 0.0)
        .then(|| Cover::of(layer.corners, size, (soft, raster)))
        .flatten();
    let grow = if cover.is_some() {
        soft / 2.0 * raster[0].max(raster[1]).max(1.0) + 1.0
    } else {
        0.0
    };
    // The rows and columns it can reach.
    let span = |values: [f32; 4], most: usize| {
        let low = values.iter().copied().fold(f32::INFINITY, f32::min) - grow;
        let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max) + grow;
        // `as` saturates; inside the frame.
        let low = (low.floor().max(0.0) as usize).min(most);
        let high = (high.ceil().max(0.0) as usize).min(most);
        low..high
    };
    let (columns, rows) = (
        span(layer.corners.map(|[x, _]| x), width),
        span(layer.corners.map(|[_, y]| y), height),
    );
    let (w, h) = (width as f64, height as f64);
    let draw = |(y, row): (usize, &mut [u8])| {
        for x in columns.clone() {
            let Some([u, v]) = inverse.apply(x as f64 + 0.5, y as f64 + 0.5) else {
                continue;
            };
            let share = match &cover {
                Some(cover) => f64::from(cover.at([x as f32 + 0.5, y as f32 + 0.5])),
                None if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) => 1.0,
                None => 0.0,
            };
            if share <= 0.0 {
                continue;
            }
            let (u, v) = (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
            let sample = bilinear(picture, (width, height), (u * w - 0.5, v * h - 0.5));
            let at = x.saturating_mul(3);
            if let Some(pixel) = row.get_mut(at..at.saturating_add(3)) {
                mix_into(pixel, sample, opacity * share);
            }
        }
    };
    out.par_chunks_mut(width.saturating_mul(3).max(1))
        .enumerate()
        .skip(rows.start)
        .take(rows.len())
        .with_min_len(ROWS)
        .for_each(draw);
}

/// M6.1286: how much of each pixel a placed frame covers with soft edges: a blend `soft` wide across each of its edges
/// inside the frame, none outside the others. M6.1291: the preview blends its frames with it too ([`cover`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    /// Where the frame's top left, top right, bottom right and bottom left corners are.
    corners: [[f32; 2]; 4],
    /// Each edge (the top, the right, the bottom and the left one), and whether it lies inside the frame (soft) or on
    /// its sides (hard).
    edges: Vec<(Edge, bool)>,
    /// 1 or -1: which side of each edge, going round, is inside.
    inside: f32,
    soft: f32,
    /// M6.1294: how wide and how high the pixels are that the blend is measured in ([`Look::raster`]), in the frame's.
    raster: [f32; 2],
}

/// M6.1291: how much of each pixel `layer` covers with the soft edges of `look` (Anti-Aliasing) on a frame of `size`,
/// as the renderer blends it; `None` without soft edges, or for a frame seen edge on.
#[must_use]
pub fn cover(look: &Look, layer: &Placed, size: (f32, f32)) -> Option<Cover> {
    let soft = look.softness();
    if soft > 0.0 && soft.is_finite() {
        Cover::of(layer.corners, size, (soft, look.edge_pixels()))
    } else {
        None
    }
}

impl Cover {
    /// The coverage of the frame placed at `corners` on a frame of `size`; `None` when it is flat (seen edge on).
    fn of(
        corners: [[f32; 2]; 4],
        size: (f32, f32),
        (soft, raster): (f32, [f32; 2]),
    ) -> Option<Self> {
        let next = corners.iter().cycle().skip(1);
        let area: f32 = corners
            .iter()
            .zip(next.clone())
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        if !area.is_finite() || area.abs() < 1e-3 {
            return None;
        }
        let inner = inner_edges(corners, size);
        let edges = corners
            .iter()
            .zip(next)
            .map(|(a, b)| {
                let edge = Edge { a: *a, b: *b };
                (edge, inner.contains(&edge))
            })
            .collect();
        let raster = raster.map(|side| {
            if side.is_finite() && side > 0.0 {
                side
            } else {
                1.0
            }
        });
        Some(Cover {
            corners,
            edges,
            inside: area.signum(),
            soft,
            raster,
        })
    }

    /// M6.1294: how many of the frame's pixels square to an edge going `[ux, uy]` (a unit vector) one of the blend's
    /// pixels is.
    fn pixels_across(&self, [ux, uy]: [f32; 2]) -> f32 {
        let [wide, high] = self.raster;
        (uy * wide).hypot(ux * high)
    }

    /// M6.1291: where across and down the placed frame (0 to 1 from its top left corner, as [`Placed::at`] takes them)
    /// the blend of each soft edge starts and ends: half the blend outside the edge and half inside it (for a frame
    /// in perspective, about there). M6.1294: and where it bends between ([`soft_knots`]), the edge among them; between
    /// them the preview's blend goes straight across.
    #[must_use]
    pub fn bends(&self) -> [Vec<f32>; 2] {
        let [top_left, top_right, bottom_right, bottom_left] = self.corners;
        let middle = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let soft = |index: usize| self.edges.get(index).is_some_and(|(_, soft)| *soft);
        // One of the blend's pixels in shares of the frame across from the edge `a` to `b` to the middle of the other
        // side.
        let share = |index: usize, a: [f32; 2], b: [f32; 2], across: [f32; 2]| {
            let (_, [ux, uy]) = Edge { a, b }.way()?;
            let apart = ((across[0] - a[0]) * uy - (across[1] - a[1]) * ux).abs();
            (soft(index) && apart.is_finite() && apart > 1e-3)
                .then(|| self.pixels_across([ux, uy]) / apart)
        };
        // M6.1294: where its S-shaped blend bends ([`soft_knots`]).
        let knots = soft_knots(self.soft);
        let bent = |from: f32, share: f32| knots.iter().map(move |knot| from + knot * share);
        let mut across = Vec::new();
        let mut down = Vec::new();
        if let Some(share) = share(3, bottom_left, top_left, middle(top_right, bottom_right)) {
            across.extend(bent(0.0, share));
        }
        if let Some(share) = share(1, top_right, bottom_right, middle(bottom_left, top_left)) {
            across.extend(bent(1.0, share));
        }
        if let Some(share) = share(0, top_left, top_right, middle(bottom_right, bottom_left)) {
            down.extend(bent(0.0, share));
        }
        if let Some(share) = share(2, bottom_right, bottom_left, middle(top_left, top_right)) {
            down.extend(bent(1.0, share));
        }
        [across, down]
    }

    /// How much of the pixel whose middle is `point` the frame covers (0 to 1).
    #[must_use]
    pub fn at(&self, [x, y]: [f32; 2]) -> f32 {
        let mut share = 1.0_f32;
        for (edge, soft) in &self.edges {
            let Some((_, [ux, uy])) = edge.way() else {
                continue;
            };
            let (px, py) = (x - edge.a[0], y - edge.a[1]);
            let inward = (ux * py - uy * px) * self.inside;
            share = share.min(if *soft {
                // M6.1294: Encore's S-shaped blend, in [`Look::raster`]'s pixels.
                soft_share(inward / self.pixels_across([ux, uy]), self.soft)
            } else if inward >= 0.0 {
                1.0
            } else {
                0.0
            });
        }
        share
    }
}

/// The colour of `picture` (RGB, `size` pixels) at `(x, y)` (pixel centres at whole numbers), mixed from the four
/// pixels round it; at the edges, the edge's.
fn bilinear(picture: &[u8], (width, height): (usize, usize), (x, y): (f64, f64)) -> [f64; 3] {
    let last = |count: usize| count.saturating_sub(1) as f64;
    let (x, y) = (x.clamp(0.0, last(width)), y.clamp(0.0, last(height)));
    // `as` saturates and cuts off what is after the point; inside the frame.
    let (left, top) = (x as usize, y as usize);
    let (right, bottom) = (
        (left + 1).min(width.saturating_sub(1)),
        (top + 1).min(height.saturating_sub(1)),
    );
    let (fx, fy) = (x - left as f64, y - top as f64);
    let pixel = |px: usize, py: usize| {
        let mut rgb = [0.0; 3];
        let at = py
            .saturating_mul(width)
            .saturating_add(px)
            .saturating_mul(3);
        if let Some(found) = picture.get(at..at.saturating_add(3)) {
            for (out, value) in rgb.iter_mut().zip(found) {
                *out = f64::from(*value);
            }
        }
        rgb
    };
    let (a, b, c, d) = (
        pixel(left, top),
        pixel(right, top),
        pixel(left, bottom),
        pixel(right, bottom),
    );
    let mut rgb = [0.0; 3];
    for (channel, out) in rgb.iter_mut().enumerate() {
        let get = |values: [f64; 3]| values.get(channel).copied().unwrap_or(0.0);
        let upper = get(a) + (get(b) - get(a)) * fx;
        let lower = get(c) + (get(d) - get(c)) * fx;
        *out = upper + (lower - upper) * fy;
    }
    rgb
}

/// How a placed frame ([`Placed`]) lies between its corners: the map from the unit square (0 to 1 across and down) to
/// them, or back.
#[derive(Debug, Clone, Copy)]
enum Map {
    /// In perspective.
    Perspective(Homography),
    /// M6.1338: evenly (bilinearly) to the four corners (top left, top right, bottom right, bottom left).
    Even([[f64; 2]; 4]),
    /// [`Map::Even`] back: from a point between the corners to where it is on the unit square.
    EvenBack([[f64; 2]; 4]),
    /// M6.1347: as [`Lay::Deep`] to the four corners.
    Deep([[f64; 2]; 4]),
    /// [`Map::Deep`] back.
    DeepBack([[f64; 2]; 4]),
}

impl Map {
    /// The map that takes the unit square's corners to `layer`'s; `None` when they do not make a quadrilateral.
    fn of(layer: &Placed) -> Option<Self> {
        let corners = layer.corners.map(|corner| corner.map(f64::from));
        let finite = corners.iter().flatten().all(|value| value.is_finite());
        match layer.lay {
            Lay::Perspective => Homography::of(layer.corners).map(Map::Perspective),
            Lay::Even => finite.then_some(Map::Even(corners)),
            Lay::Deep => finite.then_some(Map::Deep(corners)),
        }
    }

    /// The map back; `None` when it squashes the square flat.
    fn inverse(self) -> Option<Self> {
        match self {
            Map::Perspective(homography) => homography.inverse().map(Map::Perspective),
            Map::Even(corners) => Some(Map::EvenBack(corners)),
            Map::EvenBack(corners) => Some(Map::Even(corners)),
            Map::Deep(corners) => Some(Map::DeepBack(corners)),
            Map::DeepBack(corners) => Some(Map::Deep(corners)),
        }
    }

    /// Where it takes the point `(u, v)`; `None` at infinity (or, back, for a point it does not reach).
    fn apply(self, u: f64, v: f64) -> Option<[f64; 2]> {
        match self {
            Map::Perspective(homography) => homography.apply(u, v),
            Map::Even([top_left, top_right, bottom_right, bottom_left]) => {
                let between = |a: [f64; 2], b: [f64; 2], at: f64| {
                    [a[0] + (b[0] - a[0]) * at, a[1] + (b[1] - a[1]) * at]
                };
                let (top, bottom) = (
                    between(top_left, top_right, u),
                    between(bottom_left, bottom_right, u),
                );
                Some(between(top, bottom, v))
            }
            Map::EvenBack(corners) => even_back(corners, [u, v]),
            Map::Deep(corners) => {
                let deep = Deep::of(corners)?;
                let (middle, high) = deep.down(u)?;
                Some([deep.across(u), middle + (v - 0.5) * high])
            }
            Map::DeepBack(corners) => {
                let deep = Deep::of(corners)?;
                // The point is `(u, v)` on the frame: `u` evenly across, then `v` down its line.
                let across = deep.right - deep.left;
                if across.abs() < 1e-9 {
                    return None;
                }
                let at = (u - deep.left) / across;
                let (middle, high) = deep.down(at)?;
                (high.abs() > 1e-12).then(|| [at, 0.5 + (v - middle) / high])
            }
        }
    }
}

/// M6.1347: a frame laid as [`Lay::Deep`] between four corners (top left, top right, bottom right, bottom left): where
/// its left and right sides are across (each the middle of its two corners), their middles and heights.
struct Deep {
    left: f64,
    right: f64,
    middles: [f64; 2],
    heights: [f64; 2],
}

impl Deep {
    fn of([top_left, top_right, bottom_right, bottom_left]: [[f64; 2]; 4]) -> Option<Self> {
        let heights = [bottom_left[1] - top_left[1], bottom_right[1] - top_right[1]];
        (heights.iter().all(|high| high.is_finite() && *high > 0.0)).then(|| Deep {
            left: (top_left[0] + bottom_left[0]) / 2.0,
            right: (top_right[0] + bottom_right[0]) / 2.0,
            middles: [
                (top_left[1] + bottom_left[1]) / 2.0,
                (top_right[1] + bottom_right[1]) / 2.0,
            ],
            heights,
        })
    }

    /// Where the frame's line down `u` of the way across is.
    fn across(&self, u: f64) -> f64 {
        self.left + (self.right - self.left) * u
    }

    /// The middle and the height of the frame's line down `u` of the way across: its depth (one over its height) even
    /// across.
    fn down(&self, u: f64) -> Option<(f64, f64)> {
        let [left_high, right_high] = self.heights;
        let depth = (1.0 - u) / left_high + u / right_high;
        let high = 1.0 / depth;
        let [first, last] = self.middles;
        (depth > 0.0 && high.is_finite()).then_some((first + (last - first) * u, high))
    }
}

/// M6.1338: where the point `point` is on the unit square that [`Map::Even`] takes to `corners`: of the two answers
/// (a quadratic's), the one nearer the square; `None` when there is none.
fn even_back(corners: [[f64; 2]; 4], point: [f64; 2]) -> Option<[f64; 2]> {
    let [a, b, c, d] = corners;
    let cross = |p: [f64; 2], q: [f64; 2]| p[0] * q[1] - p[1] * q[0];
    let less = |p: [f64; 2], q: [f64; 2]| [p[0] - q[0], p[1] - q[1]];
    // The point is `a + u e + v f + u v g`.
    let (e, f) = (less(b, a), less(d, a));
    let g = [a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]];
    let q = less(point, a);
    // `q - u e` lies along `f + u g`: a quadratic in `u`.
    let (k2, k1, k0) = (cross(g, e), cross(q, g) - cross(e, f), cross(q, f));
    let scale = k1.abs().max(k2.abs()).max(k0.abs());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    // (Without a list: this is for every pixel.)
    let answers = if k2.abs() <= scale * 1e-9 {
        [(k1.abs() > scale * 1e-12).then(|| -k0 / k1), None]
    } else {
        let discriminant = k1 * k1 - 4.0 * k2 * k0;
        if discriminant < 0.0 {
            return None;
        }
        let root = discriminant.sqrt();
        // Without cancelling: the product of the two answers is `k0 / k2`.
        let half = -0.5 * (k1 + k1.signum() * root);
        [
            Some(half / k2),
            (half.abs() > scale * 1e-12).then(|| k0 / half),
        ]
    };
    let outside = |at: f64| (-at).max(at - 1.0).max(0.0);
    answers
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let along = [f[0] + g[0] * u, f[1] + g[1] * u];
            let length = along[0] * along[0] + along[1] * along[1];
            if !u.is_finite() || length <= 1e-18 {
                return None;
            }
            let rest = [q[0] - e[0] * u, q[1] - e[1] * u];
            let v = (rest[0] * along[0] + rest[1] * along[1]) / length;
            v.is_finite().then_some([u, v])
        })
        .min_by(|p, q| (outside(p[0]) + outside(p[1])).total_cmp(&(outside(q[0]) + outside(q[1]))))
}

/// The perspective map from the unit square (0 to 1 across and down) to four corners, as a 3 by 3 matrix by rows.
#[derive(Debug, Clone, Copy)]
struct Homography([f64; 9]);

impl Homography {
    /// The map that takes the unit square's corners (top left, top right, bottom right, bottom left) to `corners`;
    /// `None` when they do not make a quadrilateral (three in a line).
    fn of(corners: [[f32; 2]; 4]) -> Option<Self> {
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = corners.map(|corner| corner.map(f64::from));
        let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
        let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
        let den = dx1 * dy2 - dx2 * dy1;
        if !den.is_finite() || den.abs() < 1e-9 {
            return None;
        }
        let g = (sx * dy2 - dx2 * sy) / den;
        let h = (dx1 * sy - sx * dy1) / den;
        let matrix = [
            x1 - x0 + g * x1,
            x3 - x0 + h * x3,
            x0,
            y1 - y0 + g * y1,
            y3 - y0 + h * y3,
            y0,
            g,
            h,
            1.0,
        ];
        matrix
            .iter()
            .all(|value| value.is_finite())
            .then_some(Self(matrix))
    }

    /// Where it takes the point `(u, v)`; `None` at infinity.
    fn apply(self, u: f64, v: f64) -> Option<[f64; 2]> {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let w = g * u + h * v + i;
        if !w.is_finite() || w.abs() < 1e-12 {
            return None;
        }
        Some([(a * u + b * v + c) / w, (d * u + e * v + f) / w])
    }

    /// The map back; `None` when it squashes the square flat.
    fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f, g, h, i] = self.0;
        let adjugate = [
            e * i - f * h,
            c * h - b * i,
            b * f - c * e,
            f * g - d * i,
            a * i - c * g,
            c * d - a * f,
            d * h - e * g,
            b * g - a * h,
            a * e - b * d,
        ];
        let det = a * adjugate[0] + b * adjugate[3] + c * adjugate[6];
        if !det.is_finite() || det.abs() < 1e-9 {
            return None;
        }
        Some(Self(adjugate.map(|value| value / det)))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AntiAliasing, Direction, Lay, Look, Map, Options, Placed, Side, base, border_bands,
        clip_to, cover, edge_distance, feathers, fold_point, frame, placed, point, rect, shapes,
        soft_knots, soft_share, takes,
    };
    use crate::slideshow::SlideTransition;

    const SIZE: (usize, usize) = (72, 48);
    const FRAME: (f32, f32) = (72.0, 48.0);
    const RED: [u8; 3] = [200, 30, 30];
    const BLUE: [u8; 3] = [30, 30, 200];
    const MAGENTA: [u8; 3] = [255, 0, 255];

    fn filled(colour: [u8; 3]) -> Vec<u8> {
        colour.repeat(SIZE.0 * SIZE.1)
    }

    fn at(rgb: &[u8], x: usize, y: usize) -> Option<[u8; 3]> {
        let at = (y * SIZE.0 + x) * 3;
        let pixel = rgb.get(at..at + 3)?;
        Some([*pixel.first()?, *pixel.get(1)?, *pixel.get(2)?])
    }

    fn draw(kind: SlideTransition, t: f32) -> Vec<u8> {
        drawn(Look::plain(kind), t)
    }

    fn drawn(look: Look, t: f32) -> Vec<u8> {
        frame(look, &filled(RED), &filled(BLUE), t, SIZE)
    }

    fn with(kind: SlideTransition, options: Options) -> Look {
        Look {
            kind,
            options,
            pixel: 1.0,
            raster: [1.0, 1.0],
        }
    }

    fn going(kind: SlideTransition, direction: Direction) -> Look {
        with(
            kind,
            Options {
                direction,
                ..Options::FIRST
            },
        )
    }

    const NEW: [SlideTransition; 14] = [
        SlideTransition::GradientWipe,
        SlideTransition::ClockWipe,
        SlideTransition::Zoom,
        SlideTransition::Push,
        SlideTransition::Slide,
        SlideTransition::PageTurn,
        SlideTransition::CrossStretch,
        SlideTransition::Stretch,
        SlideTransition::StretchIn,
        SlideTransition::StretchOut,
        SlideTransition::StretchOver,
        SlideTransition::CubeSpin,
        SlideTransition::TumbleAway,
        SlideTransition::IrisRound,
    ];

    /// M6.1283: every new transition starts on the slide going out and ends on the one coming in, and has both on the
    /// screen half way. M6.1286: so does each played in reverse and each with its options.
    #[test]
    fn each_transition_goes_from_one_slide_to_the_next() {
        let options = [
            Options::FIRST,
            Options {
                reverse: true,
                ..Options::FIRST
            },
            Options {
                direction: Direction::SoutheastToNorthwest,
                anti_aliasing: AntiAliasing::Medium,
                position: [36.0, 24.0],
                ..Options::FIRST
            },
        ];
        for kind in NEW.into_iter().chain([SlideTransition::Wipe]) {
            for options in options {
                let look = with(kind, options);
                let count = |t: f32, colour: [u8; 3]| {
                    let rgb = drawn(look, t);
                    assert_eq!(rgb.len(), SIZE.0 * SIZE.1 * 3, "{kind:?}");
                    rgb.as_chunks::<3>()
                        .0
                        .iter()
                        .filter(|pixel| **pixel == colour)
                        .count()
                };
                let all = SIZE.0 * SIZE.1;
                let name = format!("{kind:?} {options:?}");
                assert!(count(0.0, RED) * 100 >= all * 98, "{name} at the start");
                assert!(count(1.0, BLUE) * 100 >= all * 98, "{name} at the end");
                let (red, blue) = (count(0.5, RED), count(0.5, BLUE));
                if !matches!(
                    kind,
                    SlideTransition::StretchIn | SlideTransition::StretchOut
                ) {
                    assert!(red > 0 && blue > 0, "{name} half way: {red} {blue}");
                }
            }
        }
    }

    /// M6.1283: the wipes and the moving slides put the slide coming in on the left, a whole number of pixels in.
    #[test]
    fn the_slides_come_in_from_the_left() {
        let push = draw(SlideTransition::Push, 0.25);
        assert_eq!(at(&push, 17, 10), Some(BLUE));
        assert_eq!(at(&push, 18, 10), Some(RED));
        let stretch = draw(SlideTransition::Stretch, 0.5);
        assert_eq!(at(&stretch, 35, 0), Some(BLUE));
        assert_eq!(at(&stretch, 36, 47), Some(RED));
        // Zoom grows from the top left corner.
        let zoom = draw(SlideTransition::Zoom, 0.5);
        assert_eq!(at(&zoom, 30, 20), Some(BLUE));
        assert_eq!(at(&zoom, 40, 20), Some(RED));
        assert_eq!(at(&zoom, 30, 30), Some(RED));
        // Iris Round grows round the top left corner too.
        let iris = draw(SlideTransition::IrisRound, 0.5);
        assert_eq!(at(&iris, 2, 2), Some(BLUE));
        assert_eq!(at(&iris, 70, 46), Some(RED));
        // The clock's hand starts at nine o'clock and goes clockwise: a quarter turn has uncovered the top left.
        let clock = draw(SlideTransition::ClockWipe, 0.3);
        assert_eq!(at(&clock, 10, 10), Some(BLUE));
        assert_eq!(at(&clock, 60, 40), Some(RED));
        // Stretch Over opens from a band across the middle.
        let over = draw(SlideTransition::StretchOver, 0.5);
        assert_eq!(at(&over, 36, 24), Some(BLUE));
        assert_eq!(at(&over, 36, 2), Some(RED));
    }

    /// M6.1286: Reverse plays the transition backwards with the slides swapped, as Encore's: `t` of the way through it is
    /// the forward one `1 - t` of the way through from the slide coming in to the slide going out.
    #[test]
    fn reverse_plays_it_backwards_with_the_slides_swapped() {
        for kind in NEW.into_iter().chain([SlideTransition::Wipe]) {
            let options = Options {
                direction: Direction::NorthToSouth,
                border_width: 4.0,
                border_color: MAGENTA,
                position: [20.0, 10.0],
                ..Options::FIRST
            };
            let forward = with(kind, options);
            let backward = with(
                kind,
                Options {
                    reverse: true,
                    ..options
                },
            );
            if !takes(kind).reverse {
                assert_eq!(base(backward), Side::From, "{kind:?}");
                continue;
            }
            for t in [0.2, 0.5, 0.7] {
                let played = frame(backward, &filled(RED), &filled(BLUE), t, SIZE);
                let swapped = frame(forward, &filled(BLUE), &filled(RED), 1.0 - t, SIZE);
                assert!(played == swapped, "{kind:?} at {t}");
            }
            assert_eq!(base(backward), Side::To, "{kind:?}");
        }
        // Reversed, the Wipe's slide going out leaves to the left: the right shows the slide coming in first.
        let back = drawn(
            with(
                SlideTransition::Wipe,
                Options {
                    reverse: true,
                    ..Options::FIRST
                },
            ),
            0.25,
        );
        assert_eq!(at(&back, 70, 20), Some(BLUE));
        assert_eq!(at(&back, 2, 20), Some(RED));
    }

    /// M6.1286: Encore's directions. A Wipe and a Slide go every way (slanting ones at 45 degrees in the frame's pixels);
    /// Push and the stretches go across or down (a slanting one across); Cube Spin from west to east whatever it is
    /// (M6.1351); Clock Wipe's hand starts from the side it comes from; Page Turn turns from a corner.
    #[test]
    fn the_directions_go_the_way_encore_s_do() {
        let wipe = |direction| drawn(going(SlideTransition::Wipe, direction), 0.25);
        let east_west = wipe(Direction::EastToWest);
        assert_eq!(at(&east_west, 70, 20), Some(BLUE));
        assert_eq!(at(&east_west, 2, 20), Some(RED));
        let down = wipe(Direction::NorthToSouth);
        assert_eq!(at(&down, 40, 5), Some(BLUE));
        assert_eq!(at(&down, 40, 20), Some(RED));
        // From the top left corner: x + y below a quarter of 72 + 48.
        let slanting = wipe(Direction::NorthwestToSoutheast);
        assert_eq!(at(&slanting, 15, 13), Some(BLUE));
        assert_eq!(at(&slanting, 16, 14), Some(RED));
        // The Slide's frame comes from the bottom right corner.
        let slide = drawn(
            going(SlideTransition::Slide, Direction::SoutheastToNorthwest),
            0.5,
        );
        assert_eq!(at(&slide, 60, 40), Some(BLUE));
        assert_eq!(at(&slide, 10, 40), Some(RED));
        assert_eq!(at(&slide, 60, 10), Some(RED));
        // Push from the top; slanting, across.
        let push = drawn(going(SlideTransition::Push, Direction::NorthToSouth), 0.25);
        assert_eq!(at(&push, 40, 11), Some(BLUE));
        assert_eq!(at(&push, 40, 12), Some(RED));
        for kind in [
            SlideTransition::Push,
            SlideTransition::CrossStretch,
            SlideTransition::StretchOver,
            SlideTransition::TumbleAway,
        ] {
            assert!(
                drawn(going(kind, Direction::SouthwestToNortheast), 0.4)
                    == drawn(going(kind, Direction::WestToEast), 0.4),
                "{kind:?}"
            );
            assert!(
                drawn(going(kind, Direction::NortheastToSouthwest), 0.4)
                    == drawn(going(kind, Direction::EastToWest), 0.4),
                "{kind:?}"
            );
        }
        // M6.1351: Cube Spin turns from West to East whatever its Direction, as Encore's.
        let cube = |direction| drawn(going(SlideTransition::CubeSpin, direction), 0.3);
        for direction in [
            Direction::NorthToSouth,
            Direction::NorthwestToSoutheast,
            Direction::EastToWest,
            Direction::NortheastToSouthwest,
            Direction::SoutheastToNorthwest,
            Direction::SouthToNorth,
            Direction::SouthwestToNortheast,
        ] {
            assert!(
                cube(direction) == cube(Direction::WestToEast),
                "{direction:?}"
            );
        }
        assert_eq!(at(&cube(Direction::EastToWest), 2, 23), Some(BLUE));
        // Clock Wipe from North to South starts at twelve o'clock: a little after it, just right of the top.
        let clock = |direction| drawn(going(SlideTransition::ClockWipe, direction), 0.1);
        assert_eq!(at(&clock(Direction::NorthToSouth), 40, 2), Some(BLUE));
        assert_eq!(at(&clock(Direction::WestToEast), 40, 2), Some(RED));
        // Page Turn: East to West turns the top right corner, as Northeast to Southwest does.
        let page = |direction| drawn(going(SlideTransition::PageTurn, direction), 0.2);
        assert_eq!(at(&page(Direction::EastToWest), 70, 1), Some(BLUE));
        assert_eq!(at(&page(Direction::EastToWest), 1, 46), Some(RED));
        assert!(page(Direction::NortheastToSouthwest) == page(Direction::EastToWest));
        assert_eq!(at(&page(Direction::NorthToSouth), 1, 1), Some(BLUE));
        assert_eq!(at(&page(Direction::SouthToNorth), 70, 46), Some(BLUE));
    }

    /// M6.1286: Zoom and Iris Round grow from their Position, which may be outside the frame; Iris Round's circle is
    /// round on the screen (wider in a DVD's narrow pixels).
    #[test]
    fn zoom_and_iris_grow_from_their_position() {
        let options = Options {
            position: [36.0, 24.0],
            ..Options::FIRST
        };
        let zoom = drawn(with(SlideTransition::Zoom, options), 0.5);
        assert_eq!(at(&zoom, 36, 24), Some(BLUE));
        assert_eq!(at(&zoom, 19, 13), Some(BLUE));
        assert_eq!(at(&zoom, 17, 11), Some(RED));
        assert_eq!(at(&zoom, 55, 37), Some(RED));
        let narrow = Look {
            kind: SlideTransition::IrisRound,
            options,
            pixel: 10.0 / 11.0,
            raster: [1.0, 1.0],
        };
        // Its reach a quarter of the way through: a quarter of the way to a corner, 36 x 10/11 across and 24 down.
        let reach = 0.25 * (36.0_f32 * 10.0 / 11.0).hypot(24.0);
        let shows = |x: f32, y: f32| point(narrow, 0.25, FRAME, (x, y)).map(|(side, _)| side);
        assert_eq!(shows(36.0 + reach * 1.1 * 0.97, 24.0), Some(Side::To));
        assert_eq!(shows(36.0 + reach * 1.1 * 1.03, 24.0), Some(Side::From));
        assert_eq!(shows(36.0, 24.0 + reach * 0.97), Some(Side::To));
        assert_eq!(shows(36.0, 24.0 + reach * 1.03), Some(Side::From));
        // From outside the frame, its bottom right: that corner first.
        let far = with(
            SlideTransition::IrisRound,
            Options {
                position: [100.0, 70.0],
                ..Options::FIRST
            },
        );
        let iris = drawn(far, 0.4);
        assert_eq!(at(&iris, 70, 46), Some(BLUE));
        assert_eq!(at(&iris, 2, 2), Some(RED));
    }

    /// M6.1291: Iris Round's circle at the end reaches as far as Encore's: across, the Position's distance from the middle
    /// in pixels and half the frame on the screen; down, its distance from the middle and half the frame. Encore's 4:3
    /// NTSC DVD measured these (half way, on the screen) to within a pixel at nine Positions.
    #[test]
    fn iris_round_reaches_as_far_as_encore_s() {
        let ntsc = (720.0, 480.0);
        for ([x, y], encore) in [
            ([0.0, 0.0], 838.6),
            ([720.0, 480.0], 838.6),
            ([360.0, 240.0], 406.1),
            ([360.0, 0.0], 581.5),
            ([0.0, 240.0], 727.3),
            ([200.0, 100.0], 618.9),
            ([1000.0, 600.0], 1137.5),
            ([100.0, 400.0], 710.6),
        ] {
            let look = Look {
                kind: SlideTransition::IrisRound,
                options: Options {
                    position: [x, y],
                    ..Options::FIRST
                },
                pixel: 10.0 / 11.0,
                raster: [1.0, 1.0],
            };
            let (reach, _) = super::iris_reach(&look, 1.0, ntsc, [x, y]);
            assert!(
                (reach - encore).abs() < 1.5,
                "{x},{y}: {reach} for Encore's {encore}"
            );
        }
        // Square pixels: the farthest corner, as before.
        let hd = Look {
            kind: SlideTransition::IrisRound,
            options: Options {
                position: [480.0, 270.0],
                ..Options::FIRST
            },
            pixel: 1.0,
            raster: [1.0, 1.0],
        };
        let (reach, _) = super::iris_reach(&hd, 1.0, (1920.0, 1080.0), [0.0, 0.0]);
        assert!((reach - 1440.0_f32.hypot(810.0)).abs() < 0.01);
        // M6.1291: with a border, the farthest corner on the screen (Encore's NTSC and PAL DVDs; without one, its
        // PAL reach from the top left corner).
        for (size, pixel, [x, y], border_width, encore) in [
            (ntsc, 10.0 / 11.0, [200.0, 100.0], 12.0, 605.2),
            ((720.0, 576.0), 1.094, [180.0, 144.0], 12.0, 733.7),
            ((720.0, 576.0), 1.094, [0.0, 0.0], 0.0, 948.1),
        ] {
            let look = Look {
                kind: SlideTransition::IrisRound,
                options: Options {
                    position: [x, y],
                    border_width,
                    ..Options::FIRST
                },
                pixel,
                raster: [1.0, 1.0],
            };
            let (reach, _) = super::iris_reach(&look, 1.0, size, [x, y]);
            assert!(
                (reach - encore).abs() < 2.0,
                "{x},{y}: {reach} for Encore's {encore}"
            );
        }
    }

    /// M6.1291: with a border, Wipe's slanting edges and Clock Wipe's hands are at Encore's angles on the screen (45
    /// degrees from a corner on a 4:3 NTSC DVD, its pixels 10/11 as wide as high), and the band is as many lines high
    /// as it is wide (12 lines and 13.2 pixels across for 12, as Encore's); without one, in the frame's pixels as
    /// before.
    #[test]
    fn bordered_slants_are_on_the_screen() {
        let ntsc = (720.0, 480.0);
        let look = |kind, direction, border_width| Look {
            kind,
            options: Options {
                direction,
                border_width,
                border_color: [255, 0, 255],
                ..Options::FIRST
            },
            pixel: 10.0 / 11.0,
            raster: [1.0, 1.0],
        };
        // Half way through, the middle of a bordered diagonal Wipe's band is where x 10/11 + y is half of 720 10/11
        // + 480, as Encore's; Encore's band was 12 lines down, 13.2 pixels across.
        let wipe = look(SlideTransition::Wipe, Direction::NorthwestToSoutheast, 12.0);
        let middle = (720.0 * 10.0 / 11.0 + 480.0) / 2.0;
        let at = |x: f32| (middle - x * 10.0 / 11.0, x);
        for x in [100.0, 360.0, 600.0] {
            let (y, _) = at(x);
            let distance = super::wipe_distance(&wipe, 0.5, ntsc, [x, y]);
            assert!(distance.abs() < 1e-3, "{x}: {distance}");
            let down = super::wipe_distance(&wipe, 0.5, ntsc, [x, y + 6.0]);
            assert!((down + 6.0).abs() < 1e-3, "{x}: {down}");
            let across = super::wipe_distance(&wipe, 0.5, ntsc, [x + 6.6, y]);
            assert!((across + 6.0).abs() < 1e-3, "{x}: {across}");
        }
        // Without a border: 45 degrees in the pixels, across the slant (M6.1286).
        let plain = look(SlideTransition::Wipe, Direction::NorthwestToSoutheast, 0.0);
        let edge = super::wipe_distance(&plain, 0.5, ntsc, [600.0, 0.0]);
        assert!(edge.abs() < 1e-3, "{edge}");
        // Clock Wipe from the north west: with a border its hand starts at 45 degrees on the screen (1.1 pixels
        // across for each line up), without one at 45 degrees in the pixels; a level hand's band is 12 lines down, an
        // upright one's 13.2 pixels across.
        let clock = look(
            SlideTransition::ClockWipe,
            Direction::NorthwestToSoutheast,
            12.0,
        );
        let up = 110.0;
        let start = [360.0 - up * 1.1, 240.0 - up];
        let on = super::clock_distance(&clock, 0.25, ntsc, start).unwrap_or(f32::NAN);
        assert!(on.abs() < 1e-2, "{on}");
        let plain = look(
            SlideTransition::ClockWipe,
            Direction::NorthwestToSoutheast,
            0.0,
        );
        let on =
            super::clock_distance(&plain, 0.25, ntsc, [360.0 - up, 240.0 - up]).unwrap_or(f32::NAN);
        assert!(on.abs() < 1e-2, "{on}");
        // Half way through, a Clock Wipe from the west has its hand level at three o'clock: half its band is 6 lines
        // down; one from the north has it upright at six o'clock: 6.6 pixels across (6 lines' width on the screen).
        let level = look(SlideTransition::ClockWipe, Direction::WestToEast, 12.0);
        let below = super::clock_distance(&level, 0.5, ntsc, [500.0, 246.0]).unwrap_or(f32::NAN);
        assert!((below.abs() - 6.0).abs() < 1e-2, "{below}");
        let upright = look(SlideTransition::ClockWipe, Direction::NorthToSouth, 12.0);
        let beside = super::clock_distance(&upright, 0.5, ntsc, [366.6, 400.0]).unwrap_or(f32::NAN);
        assert!((beside.abs() - 6.0).abs() < 1e-2, "{beside}");
        // Iris Round's band likewise: half of it 6 lines above its top, 6.6 pixels beside its side, and only 4.24
        // lines out square to it at 45 degrees on the screen.
        let iris = Look {
            options: Options {
                position: [360.0, 240.0],
                ..look(SlideTransition::IrisRound, Direction::WestToEast, 12.0).options
            },
            ..look(SlideTransition::IrisRound, Direction::WestToEast, 12.0)
        };
        let (radius, _) = super::iris_reach(&iris, 0.25, ntsc, [360.0, 240.0]);
        let slant = (radius + 6.0 / std::f32::consts::SQRT_2) / std::f32::consts::SQRT_2;
        for [x, y] in [
            [360.0, 240.0 - radius - 6.0],
            [360.0 + (radius + 6.0) * 1.1, 240.0],
            [360.0 + slant * 1.1, 240.0 + slant],
        ] {
            let out = super::iris_distance(&iris, 0.25, ntsc, [x, y]);
            assert!((out + 6.0).abs() < 1e-2, "{x},{y}: {out}");
        }
    }

    /// M6.1302: a border's band is as many lines as Encore's SD Blu-ray drew: the width of that many of the frame's
    /// pixels on the screen, rounded up to an even number of lines; a narrow one whole pixels.
    #[test]
    fn bands_are_as_wide_as_encore_s() {
        let pal = 160.0 / 117.0 * 576.0 / 720.0;
        for (width, lines, across) in [
            (8.0, 10.0, 9.12),
            (12.0, 14.0, 12.85),
            (16.0, 18.0, 16.43),
            (24.0, 28.0, 25.57),
            (32.0, 36.0, 32.89),
            (48.0, 54.0, 49.32),
            (64.0, 72.0, 65.79),
            (96.0, 106.0, 96.85),
        ] {
            let band = super::band_lines(width, pal);
            assert_eq!(band, lines, "{width}");
            // Across an upright edge, in the frame's pixels, as Encore's measured (12 on its DVD) to 0.1.
            assert!((band / pal - across).abs() < 0.1, "{width}: {}", band / pal);
        }
        let ntsc = 10.0 / 11.0;
        for (width, lines, across) in [
            (6.0, 6.0, 6.65),
            (7.0, 8.0, 8.83),
            (12.0, 12.0, 13.2),
            (13.0, 12.0, 13.15),
            (24.0, 22.0, 24.18),
            (48.0, 44.0, 48.37),
            (96.0, 88.0, 96.79),
        ] {
            let band = super::band_lines(width, ntsc);
            assert_eq!(band, lines, "{width}");
            assert!(
                (band / ntsc - across).abs() < 0.1,
                "{width}: {}",
                band / ntsc
            );
        }
        // Narrow ones whole pixels, on either.
        for (width, lines) in [(1.0, 2.0), (2.0, 2.0), (3.0, 4.0), (4.0, 4.0), (5.0, 6.0)] {
            assert_eq!(super::band_lines(width, pal), lines, "{width}");
            assert_eq!(super::band_lines(width, ntsc), lines, "{width}");
        }
        // M6.1372: not on a 16:9 frame, NTSC's or PAL's: as many lines on the screen (Encore's 16:9 DVDs).
        for (width, ntsc_lines, pal_lines) in [(3.0, 4.0, 6.0), (5.0, 8.0, 8.0)] {
            assert_eq!(super::band_lines(width, 40.0 / 33.0), ntsc_lines, "{width}");
            assert_eq!(
                super::band_lines(width, pal * 4.0 / 3.0),
                pal_lines,
                "{width}"
            );
        }
        // Square pixels (an HD frame's, a hair off 1 in f32): the width.
        let square = 16.0 / 9.0 * 1080.0 / 1920.0;
        assert_eq!(super::band_lines(12.0, square), 12.0);
        assert_eq!(super::band_lines(12.0, 1.000_000_1), 12.0);
        // In the raster's pixels: a PAL frame's are a line square (M6.1329).
        let look = Look {
            kind: SlideTransition::Wipe,
            options: Options {
                border_width: 24.0,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel: pal,
            raster: super::raster(false),
        };
        let (band, _) = super::border_width(&look).unwrap_or_default();
        assert!((band - 28.0).abs() < 1e-3, "{band}");
    }

    /// M6.1359 (docs/encore-behavior.md 9.96): on an NTSC DVD Encore drew a border 3 wide 4 pixels across a West to
    /// East Wipe's edge on every frame and 4 lines down a North to South one (whole pixels of the frame), and one 7 wide
    /// 8.8 pixels across (8 lines on the screen): a narrow band is not as many lines on the screen (4.4 pixels, 4 or 5).
    #[test]
    fn a_narrow_band_is_whole_pixels_across_an_upright_edge() {
        let look = |direction, border_width| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel: 10.0 / 11.0,
            raster: super::raster(false),
        };
        let count = |look: Look, t: f32, upright: bool| {
            let out = frame(look, &filled(RED), &filled(BLUE), t, SIZE);
            (0..if upright { SIZE.0 } else { SIZE.1 })
                .filter(|index| {
                    let (x, y) = if upright { (*index, 24) } else { (36, *index) };
                    at(&out, x, y) == Some(MAGENTA)
                })
                .count()
        };
        for step in 1..19u8 {
            let t = f32::from(step) / 20.0 + 0.013;
            assert_eq!(count(look(Direction::WestToEast, 3.0), t, true), 4, "{t}");
            assert_eq!(
                count(look(Direction::NorthToSouth, 3.0), t, false),
                4,
                "{t}"
            );
            // M6.1366: 8 lines on the screen, 8.86 pixels across on this frame: its ends cover pixels in part.
            let wide = count(look(Direction::WestToEast, 7.0), t, true);
            assert!((7..=8).contains(&wide), "{t}: {wide}");
        }
    }

    /// M6.1366 (docs/encore-behavior.md 9.99): on its NTSC DVD (frames drawn whole, no Anti-Aliasing) Encore steps a
    /// Wipe's band across a level or upright edge: `j` frames into a 60-frame Wipe the edge is the last whole line of
    /// the 480 lines down (a narrow band's of the 720 pixels across; a wide band's of the 655 lines the frame's width is
    /// on the screen, 873 at 16:9) `j / 59` of the way, the band as many of them as it is wide, half on each side, and
    /// the pixels at its ends as much in it as their span is. Measured: a border 7 wide 2 frames in covered x 19 by
    /// 0.24, x 20 to 27 and x 28 by 0.58; 10 frames in x 117 by 0.39, 118 to 125, 126 by 0.42; a border 3 wide x 46 to
    /// 49 four frames in (x 47 to 50 before), rows 30 to 33 down (31 to 34 before), and a border 7 wide rows 12 to 19 two
    /// frames in.
    #[test]
    fn a_band_steps_as_encores_on_a_dvd() {
        let ntsc = (720.0, 480.0);
        let look = |direction, border_width, pixel| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel,
            raster: super::raster(false),
        };
        let band = |look: &Look| super::border_width(look).map_or(0.0, |(band, _)| band);
        let share = |look: &Look, j: u8, [x, y]: [f32; 2]| {
            super::stepped_band(look, f32::from(j) / 59.0, ntsc, [x, y], (band(look), false))
                .unwrap_or(f32::NAN)
        };
        let across = |look: &Look, j: u8| -> Vec<(u16, f32)> {
            (0..720_u16)
                .map(|x| (x, share(look, j, [f32::from(x), 240.0])))
                .filter(|(_, share)| *share > 0.0)
                .collect()
        };
        let wide = look(Direction::WestToEast, 7.0, 10.0 / 11.0);
        for (j, first, (left, right)) in [(2, 19, (0.24, 0.58)), (10, 117, (0.39, 0.42))] {
            let covered = across(&wide, j);
            assert_eq!(covered.len(), 10, "{j}: {covered:?}");
            assert_eq!(covered.first().map(|(x, _)| *x), Some(first), "{j}");
            for (index, (x, share)) in covered.iter().enumerate() {
                let expected = match index {
                    0 => left,
                    9 => right,
                    _ => 1.0,
                };
                assert!((share - expected).abs() < 0.04, "{j} {x}: {share}");
            }
        }
        let narrow = look(Direction::WestToEast, 3.0, 10.0 / 11.0);
        let covered: Vec<u16> = across(&narrow, 4).iter().map(|(x, _)| *x).collect();
        assert_eq!(covered, [46, 47, 48, 49]);
        assert!(across(&narrow, 4).iter().all(|(_, share)| *share == 1.0));
        let down = |look: &Look, j: u8| -> Vec<u16> {
            (0..480_u16)
                .filter(|y| share(look, j, [360.0, f32::from(*y)]) > 0.0)
                .collect()
        };
        assert_eq!(
            down(&look(Direction::NorthToSouth, 3.0, 10.0 / 11.0), 4),
            [30, 31, 32, 33]
        );
        assert_eq!(
            down(&look(Direction::NorthToSouth, 7.0, 10.0 / 11.0), 2),
            (12..20).collect::<Vec<u16>>()
        );
        // 16:9: 873 lines across; a border 7 is 10 of them (8.25 pixels), two frames in from line 24.
        let wide = look(Direction::WestToEast, 7.0, 40.0 / 33.0);
        let covered = across(&wide, 2);
        let total: f32 = covered.iter().map(|(_, share)| share).sum();
        assert!((total - 10.0 * 720.0 / 873.0).abs() < 0.15, "{covered:?}");
        assert_eq!(covered.first().map(|(x, _)| *x), Some(19));
        // Coming in from the east: the same steps from the other side.
        let back = look(Direction::EastToWest, 3.0, 10.0 / 11.0);
        let covered: Vec<u16> = across(&back, 4).iter().map(|(x, _)| *x).collect();
        assert_eq!(covered, [670, 671, 672, 673]);
        // Drawn into the frame: the band's ends are the slides mixed with its colour.
        let out = frame(
            wide_look(),
            &vec![255; 720 * 480 * 3],
            &vec![0; 720 * 480 * 3],
            2.0 / 59.0,
            (720, 480),
        );
        assert_eq!(at_wide(&out, 20), Some(MAGENTA));
        assert_ne!(at_wide(&out, 19), Some(MAGENTA));
        assert_ne!(at_wide(&out, 19), Some([0, 0, 0]));
        assert_ne!(at_wide(&out, 19), Some([255, 255, 255]));
        // Not stepped: a slanting edge (M6.1372: square pixels are, 9.101).
        let slanting = look(Direction::NorthwestToSoutheast, 7.0, 10.0 / 11.0);
        let share = super::stepped_band(&slanting, 0.5, ntsc, [360.0, 240.0], (8.0, false));
        assert!(share.is_none());
    }

    /// M6.1372 (docs/encore-behavior.md 9.101): Encore's PAL DVD and its 720p59.94 Blu-ray step their bands so too. PAL
    /// (frame `k` of a 50-frame Wipe `k / 50` of the way): a border 2 wide whole pixels x 13 and 14 one frame in, 502 and
    /// 503 at 35 (Encore's floor of 503.99... in double precision, 0.7 a hair less) and 647 and 648 at 45; a border 7
    /// wide on the 788 lines across, x 96 by 0.11, 97 to 103 and 104 by 0.13 seven frames in; a border 5 wide rows 8 to
    /// 13 one frame in. 16:9 PAL, no narrow band: a border 3 wide 6 of its 1050 lines, x 12 by 0.72, 13 to 15 and 16 by
    /// 0.44 one frame in; down, rows 8 to 13. 720p59.94 (frame `j` of 121 `(j - 1) / 119`): a border 5 wide x 7 to 12
    /// two frames in (8 to 13 rounded before), a border 7 wide rows 2 to 9; no band at frames 0 and 1.
    #[test]
    fn a_band_steps_on_pal_and_hd_frames() {
        let look = |direction, border_width, pixel| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel,
            raster: super::raster(false),
        };
        let share = |look: &Look, t: f32, size: (f32, f32), [x, y]: [f32; 2]| {
            let band = super::border_width(look).map_or(0.0, |(band, _)| band);
            super::stepped_band(look, t, size, [x, y], (band, false)).unwrap_or(f32::NAN)
        };
        let across = |look: &Look, t: f32, size: (f32, f32)| -> Vec<(u16, f32)> {
            (0..1280_u16)
                .filter(|x| f32::from(*x) < size.0)
                .map(|x| (x, share(look, t, size, [f32::from(x), size.1 / 2.0])))
                .filter(|(_, share)| *share > 0.005)
                .collect()
        };
        let down = |look: &Look, t: f32, size: (f32, f32)| -> Vec<u16> {
            (0..720_u16)
                .filter(|y| f32::from(*y) < size.1)
                .filter(|y| share(look, t, size, [size.0 / 2.0, f32::from(*y)]) > 0.005)
                .collect()
        };
        let whole = |covered: &[(u16, f32)]| -> Vec<u16> {
            assert!(
                covered.iter().all(|(_, share)| *share == 1.0),
                "{covered:?}"
            );
            covered.iter().map(|(x, _)| *x).collect()
        };
        let ends = |covered: &[(u16, f32)], first: u16, (left, right): (f32, f32), count: usize| {
            assert_eq!(covered.len(), count, "{covered:?}");
            assert_eq!(covered.first().map(|(x, _)| *x), Some(first), "{covered:?}");
            let shares: Vec<f32> = covered.iter().map(|(_, share)| *share).collect();
            assert!(
                (shares.first().copied().unwrap_or(0.0) - left).abs() < 0.03,
                "{shares:?}"
            );
            assert!(
                (shares.last().copied().unwrap_or(0.0) - right).abs() < 0.03,
                "{shares:?}"
            );
        };
        let pal = (720.0, 576.0);
        let four_three = 160.0 / 117.0 * 576.0 / 720.0;
        let two = look(Direction::WestToEast, 2.0, four_three);
        for (k, first) in [(1_u8, 13_u16), (35, 502), (45, 647)] {
            let t = f32::from(k) / 50.0;
            assert_eq!(whole(&across(&two, t, pal)), [first, first + 1], "{k}");
        }
        let seven = look(Direction::WestToEast, 7.0, four_three);
        ends(&across(&seven, 7.0 / 50.0, pal), 96, (0.11, 0.13), 9);
        let five_down = look(Direction::NorthToSouth, 5.0, four_three);
        assert_eq!(
            down(&five_down, 1.0 / 50.0, pal),
            (8..14).collect::<Vec<u16>>()
        );
        let sixteen_nine = four_three * 4.0 / 3.0;
        let three = look(Direction::WestToEast, 3.0, sixteen_nine);
        ends(&across(&three, 1.0 / 50.0, pal), 12, (0.72, 0.44), 5);
        let three_down = look(Direction::NorthToSouth, 3.0, sixteen_nine);
        assert_eq!(
            down(&three_down, 1.0 / 50.0, pal),
            (8..14).collect::<Vec<u16>>()
        );
        let hd = (1280.0, 720.0);
        let five = look(Direction::WestToEast, 5.0, 1.0);
        assert_eq!(
            whole(&across(&five, 1.0 / 119.0, hd)),
            (7..13).collect::<Vec<u16>>()
        );
        let seven_down = look(Direction::NorthToSouth, 7.0, 1.0);
        assert_eq!(
            down(&seven_down, 1.0 / 119.0, hd),
            (2..10).collect::<Vec<u16>>()
        );
        assert!(across(&five, 0.0, hd).is_empty());
    }

    /// M6.1372 (docs/encore-behavior.md 9.101): Encore's NTSC SD Blu-ray steps a Wipe's band as its DVD does, a field at
    /// a time (field `f` of the 61-frame Wipe `(f - 2) / 118` of the way), down in the field's 240 lines. Measured: a
    /// border 7 wide 4 fields in covered x 7 by 0.33, x 8 to 15 and x 16 by 0.49 (8 fields in: x 31 by 0.16 to x 40 by
    /// 0.66; a hard band of 9 pixels before); a border 3 wide x 28 to 31 seven fields in and x 333 to 336 at 57 (x 29 to
    /// 32 and 334 to 337 before); a border 7 wide down field lines 14 to 21 at 11 and 103 to 110 at 55 (15 to 22 and 104
    /// to 111 before); no band in the first three fields (half a band at the edge before).
    #[test]
    fn a_band_steps_on_an_sd_blu_ray_s_fields() {
        let ntsc = (720.0, 480.0);
        let look = |direction, border_width| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel: 10.0 / 11.0,
            raster: super::raster(true),
        };
        let band = |look: &Look| super::border_width(look).map_or(0.0, |(band, _)| band);
        let share = |look: &Look, field: u8, [x, y]: [f32; 2]| {
            let t = (f32::from(field) - 2.0) / 118.0;
            super::stepped_band(look, t, ntsc, [x, y], (band(look), false)).unwrap_or(f32::NAN)
        };
        let across = |look: &Look, field: u8| -> Vec<(u16, f32)> {
            (0..720_u16)
                .map(|x| (x, share(look, field, [f32::from(x), 240.0])))
                .filter(|(_, share)| *share > 0.0)
                .collect()
        };
        let wide = look(Direction::WestToEast, 7.0);
        for (field, first, (left, right)) in [(4, 7, (0.33, 0.49)), (8, 31, (0.16, 0.66))] {
            let covered = across(&wide, field);
            assert_eq!(covered.len(), 10, "{field}: {covered:?}");
            assert_eq!(covered.first().map(|(x, _)| *x), Some(first), "{field}");
            for (index, (x, share)) in covered.iter().enumerate() {
                let expected = match index {
                    0 => left,
                    9 => right,
                    _ => 1.0,
                };
                assert!((share - expected).abs() < 0.04, "{field} {x}: {share}");
            }
        }
        let narrow = look(Direction::WestToEast, 3.0);
        for (field, first) in [(7, 28), (57, 333)] {
            let covered: Vec<u16> = across(&narrow, field).iter().map(|(x, _)| *x).collect();
            assert_eq!(covered, (first..first + 4).collect::<Vec<u16>>(), "{field}");
        }
        // Down in the field's lines: field line r is the frame's lines 2r and 2r + 1.
        let down = look(Direction::NorthToSouth, 7.0);
        for (field, first) in [(11_u8, 28_u16), (55, 206)] {
            let rows: Vec<u16> = (0..480_u16)
                .filter(|y| share(&down, field, [360.0, f32::from(*y)]) > 0.0)
                .collect();
            assert_eq!(rows, (first..first + 16).collect::<Vec<u16>>(), "{field}");
        }
        for field in 0..3 {
            assert!(across(&wide, field).is_empty(), "{field}");
        }
    }

    /// M6.1372 (docs/encore-behavior.md 9.101): with Anti-Aliasing, Encore's DVD gives each line of a stepped band its
    /// table's share at its distance from the band's ends (9.65), the bright side's long tail outside a dark band, and
    /// takes an upright edge's pixels between the lines' middles. Measured (NTSC, a border 7 wide): Low down, two frames
    /// in, rows 2 to 13 at 0.012, 0.200, 0.800, 0.988, 1, 1, 1, 1, 0.988, 0.800, 0.200, 0.012; Low across, three frames
    /// in, x 18 to 30 at 0.083, 0.349, 0.827, 0.988, 1, 1, 1, 0.998, 0.992, 0.894, 0.553, 0.143, 0.012; High across,
    /// three frames in, x 15 to 32 at 0.012, 0.027, 0.060, 0.170, 0.409, 0.780, 0.961, 1, 1, 1, 1, 0.969, 0.851,
    /// 0.557, 0.231, 0.082, 0.027, 0.012 (the band's inner lines a little darker than the table's dark side, 55 and 11
    /// steps where it has 63 and 17). No band before the Wipe starts.
    #[test]
    fn an_anti_aliased_band_takes_encore_s_table() {
        let ntsc = (720.0, 480.0);
        let look = |direction, anti_aliasing| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width: 7.0,
                border_color: MAGENTA,
                anti_aliasing,
                ..Options::FIRST
            },
            pixel: 10.0 / 11.0,
            raster: super::raster(false),
        };
        let share = |look: &Look, j: u8, [x, y]: [f32; 2], bright: bool| {
            let t = (f32::from(j) - 1.0) / 59.0;
            super::stepped_band(look, t, ntsc, [x, y], (8.0, bright)).unwrap_or(f32::NAN)
        };
        let low_down = look(Direction::NorthToSouth, AntiAliasing::Low);
        let rows: Vec<f32> = (2..14_u16)
            .map(|y| share(&low_down, 2, [360.0, f32::from(y)], false))
            .collect();
        let measured = [
            0.012, 0.2, 0.8, 0.988, 1.0, 1.0, 1.0, 1.0, 0.988, 0.8, 0.2, 0.012,
        ];
        for (row, (ours, theirs)) in rows.iter().zip(measured).enumerate() {
            assert!(
                (ours - theirs).abs() < 0.01,
                "row {}: {ours} {theirs}",
                row + 2
            );
        }
        assert_eq!(share(&low_down, 2, [360.0, 1.0], false), 0.0);
        assert_eq!(share(&low_down, 2, [360.0, 14.0], false), 0.0);
        let check = |look: &Look, first: u16, measured: &[f32], within: f32| {
            for (x, theirs) in (first..).zip(measured) {
                let ours = share(look, 3, [f32::from(x), 240.0], false);
                assert!((ours - theirs).abs() < within, "x {x}: {ours} {theirs}");
            }
            assert!(share(look, 3, [f32::from(first) - 1.0, 240.0], false) < 0.01);
        };
        check(
            &look(Direction::WestToEast, AntiAliasing::Low),
            18,
            &[
                0.083, 0.349, 0.827, 0.988, 1.0, 1.0, 1.0, 0.998, 0.992, 0.894, 0.553, 0.143, 0.012,
            ],
            0.03,
        );
        check(
            &look(Direction::WestToEast, AntiAliasing::High),
            15,
            &[
                0.012, 0.027, 0.060, 0.170, 0.409, 0.780, 0.961, 1.0, 1.0, 1.0, 1.0, 0.969, 0.851,
                0.557, 0.231, 0.082, 0.027, 0.012,
            ],
            // High's dark side in the band is a little darker on the DVD than the table (0.04 at most).
            0.04,
        );
        // A band brighter than the slides has the long tail inside it: High's first line out is 63 of 219 steps in it,
        // a dark band's 66 (219 - 153).
        let high_down = look(Direction::NorthToSouth, AntiAliasing::High);
        let out = |bright| share(&high_down, 2, [360.0, 3.0], bright);
        assert!((out(true) - 63.0 / 219.0).abs() < 1e-4, "{}", out(true));
        assert!((out(false) - 66.0 / 219.0).abs() < 1e-4, "{}", out(false));
        // Before the Wipe starts, none.
        for j in 0..2 {
            assert_eq!(share(&low_down, j, [360.0, 0.0], false), 0.0);
            assert_eq!(share(&low_down, j, [360.0, 479.0], false), 0.0);
        }
    }

    /// A Wipe from the west with a border 7 wide on an NTSC DVD's 4:3 frame.
    fn wide_look() -> Look {
        Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction: Direction::WestToEast,
                border_width: 7.0,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel: 10.0 / 11.0,
            raster: super::raster(false),
        }
    }

    /// The pixel at `x` on line 240 of a 720 x 480 frame.
    fn at_wide(rgb: &[u8], x: usize) -> Option<[u8; 3]> {
        let i = (240 * 720 + x) * 3;
        rgb.get(i..i + 3).and_then(|p| <[u8; 3]>::try_from(p).ok())
    }

    /// M6.1292: a border's band is counted in Encore's pixels for the frame ([`super::raster`]): on a field of an HD
    /// frame 12 is 24 lines high across a level or slanting edge (12 of the field's lines) and 12 pixels across an
    /// upright one; Zoom's frame on an NTSC DVD has it 13.2 pixels across its upright edge and 12 lines down its level
    /// one, as Encore's. M6.1329: a PAL frame's pixels are a line square too, on the screen.
    #[test]
    fn bands_are_in_encore_s_pixels() {
        assert_eq!(super::raster(false), [1.0, 1.0]);
        assert_eq!(super::raster(true), [1.0, 2.0]);
        let pal = super::raster(false);
        let look = |direction, pixel, raster| Look {
            kind: SlideTransition::Wipe,
            options: Options {
                direction,
                border_width: 12.0,
                border_color: MAGENTA,
                ..Options::FIRST
            },
            pixel,
            raster,
        };
        // Half of the band is 6 of the pixels from its middle.
        let half = |look: &Look, size, [x, y]: [f32; 2], [dx, dy]: [f32; 2]| {
            let middle = super::wipe_distance(look, 0.5, size, [x, y]);
            let off = super::wipe_distance(look, 0.5, size, [x + dx, y + dy]);
            assert!(middle.abs() < 1e-3, "{middle}");
            assert!((off.abs() - 6.0).abs() < 1e-2, "{off}");
        };
        let hd = (1920.0, 1080.0);
        let field = [1.0, 2.0];
        let slant = look(Direction::NorthwestToSoutheast, 1.0, field);
        half(&slant, hd, [960.0, 540.0], [0.0, 12.0]);
        half(&slant, hd, [960.0, 540.0], [12.0, 0.0]);
        half(
            &look(Direction::NorthToSouth, 1.0, field),
            hd,
            [100.0, 540.0],
            [0.0, 12.0],
        );
        half(
            &look(Direction::WestToEast, 1.0, field),
            hd,
            [960.0, 100.0],
            [6.0, 0.0],
        );
        // A whole HD frame's are a line square.
        half(
            &look(Direction::NorthToSouth, 1.0, [1.0, 1.0]),
            hd,
            [100.0, 540.0],
            [0.0, 6.0],
        );
        let sd = (720.0, 576.0);
        let pixel = 160.0 / 117.0 * 576.0 / 720.0;
        let down = 6.0 * pal[1];
        let across = 6.0 * pal[0] / pixel;
        half(
            &look(Direction::NorthToSouth, pixel, pal),
            sd,
            [100.0, 288.0],
            [0.0, down],
        );
        half(
            &look(Direction::WestToEast, pixel, pal),
            sd,
            [360.0, 100.0],
            [across, 0.0],
        );
        // Zoom from the top left corner half way: its frame's right edge at x 36, its bottom one at y 24.
        let zoom = |raster| {
            frame(
                Look {
                    kind: SlideTransition::Zoom,
                    ..look(Direction::WestToEast, 10.0 / 11.0, raster)
                },
                &filled(RED),
                &filled(BLUE),
                0.5,
                SIZE,
            )
        };
        let ntsc = zoom([1.0, 1.0]);
        // 6.6 pixels on each side of the upright edge (the middles of 29 and 42 are 6.5 away), 6 lines on each side
        // of the level one.
        for x in [29, 30, 41, 42] {
            assert_eq!(at(&ntsc, x, 10), Some(MAGENTA), "{x}");
        }
        assert_ne!(at(&ntsc, 28, 10), Some(MAGENTA));
        assert_ne!(at(&ntsc, 43, 10), Some(MAGENTA));
        assert_eq!(at(&ntsc, 10, 29), Some(MAGENTA));
        assert_ne!(at(&ntsc, 10, 30), Some(MAGENTA));
        assert_ne!(at(&ntsc, 10, 17), Some(MAGENTA));
        // A field's: 12 lines on each side of the level edge, 6.6 pixels across the upright one still.
        let field = zoom([1.0, 2.0]);
        assert_eq!(at(&field, 10, 35), Some(MAGENTA));
        assert_ne!(at(&field, 10, 36), Some(MAGENTA));
        assert_eq!(at(&field, 42, 10), Some(MAGENTA));
        // The preview's band along Zoom's frame is as wide (its strips across the upright edge).
        let bands = border_bands(
            Look {
                kind: SlideTransition::Zoom,
                ..look(Direction::WestToEast, 10.0 / 11.0, [1.0, 1.0])
            },
            0.5,
            FRAME,
        );
        // Its points above the level edge's band are the upright edge's.
        let row = bands
            .iter()
            .flat_map(|band| band.iter())
            .filter(|[_, y, _]| *y < 12.0)
            .fold(
                (f32::INFINITY, f32::NEG_INFINITY),
                |(low, high), [x, _, _]| (low.min(*x), high.max(*x)),
            );
        assert!(
            (row.0 - 29.4).abs() < 1e-2 && (row.1 - 42.6).abs() < 1e-2,
            "{row:?}"
        );
    }

    /// M6.1294: soft edges blend in Encore's S-shaped curve, as its 1080i Blu-ray shows them (a Wipe's edge on a pixel
    /// boundary): half a pixel past the edge 0.201, 0.255 and 0.295 of the way at Low, Medium and High, a pixel and a
    /// half past it 0.014, 0.046 and 0.078 (with a border and without); across a level edge in a field's lines; and
    /// the preview, straight between its bends, stays within a hundredth of the curve.
    #[test]
    fn soft_edges_blend_as_encore_s() {
        let encore = [
            (AntiAliasing::Low, 0.201, 0.014),
            (AntiAliasing::Medium, 0.255, 0.046),
            (AntiAliasing::High, 0.295, 0.078),
        ];
        for (level, near, far) in encore {
            let soft = level.softness();
            let (ours_near, ours_far) = (soft_share(-0.5, soft), soft_share(-1.5, soft));
            assert!((ours_near - near).abs() < 0.012, "{level:?}: {ours_near}");
            assert!((ours_far - far).abs() < 0.012, "{level:?}: {ours_far}");
            assert!((soft_share(0.0, soft) - 0.5).abs() < 1e-6);
            assert!((soft_share(-0.5, soft) + soft_share(0.5, soft) - 1.0).abs() < 1e-5);
            assert_eq!(soft_share(-soft, soft), 0.0);
            assert_eq!(soft_share(soft, soft), 1.0);
            let knots = soft_knots(soft);
            assert!(knots.contains(&0.0) && knots.first() == Some(&(-soft / 2.0)));
            for pair in knots.windows(2) {
                let (a, b) = match pair {
                    [a, b] => (*a, *b),
                    _ => continue,
                };
                for step in 1..10 {
                    let share = step as f32 / 10.0;
                    let straight =
                        soft_share(a, soft) + (soft_share(b, soft) - soft_share(a, soft)) * share;
                    let curve = soft_share(a + (b - a) * share, soft);
                    assert!(
                        (straight - curve).abs() < 0.01,
                        "{level:?} {a} {b}: {straight} {curve}"
                    );
                }
            }
        }
        assert_eq!(AntiAliasing::Off.softness(), 0.0);
        assert_eq!(soft_share(-0.1, 0.0), 0.0);
        assert_eq!(soft_share(0.1, 0.0), 1.0);
        // A Wipe from the west half way across 72 pixels, at High without a border: the slide coming in (blue) shows
        // 0.698 of the way half a pixel west of the edge, 0.302 half a pixel east of it.
        let soft = AntiAliasing::High.softness();
        let blue = |share: f32| 30.0 + 170.0 * share;
        let look = with(
            SlideTransition::Wipe,
            Options {
                anti_aliasing: AntiAliasing::High,
                ..Options::FIRST
            },
        );
        let out = drawn(look, 0.5);
        for (x, distance) in [(35, 0.5), (36, -0.5), (37, -1.5)] {
            let got = at(&out, x, 10).map(|[_, _, b]| f32::from(b));
            assert!(
                got.is_some_and(|b| (b - blue(soft_share(distance, soft))).abs() <= 1.5),
                "{x}: {got:?}"
            );
        }
        // From the north on a field of an HD frame: the blend is as many of the field's lines across as pixels across
        // an upright edge, twice as many of the frame's lines.
        let field = Look {
            raster: [1.0, 2.0],
            ..with(
                SlideTransition::Wipe,
                Options {
                    direction: Direction::NorthToSouth,
                    anti_aliasing: AntiAliasing::High,
                    ..Options::FIRST
                },
            )
        };
        let out = drawn(field, 0.5);
        for (y, distance) in [(23, 0.25), (24, -0.25), (25, -0.75), (27, -1.75)] {
            let got = at(&out, 10, y).map(|[_, _, b]| f32::from(b));
            assert!(
                got.is_some_and(|b| (b - blue(soft_share(distance, soft))).abs() <= 1.5),
                "{y}: {got:?}"
            );
        }
    }

    /// M6.1286: the border is a band of its colour as wide as asked on the edge, half on each side, not along the
    /// frame's own sides; Anti-Aliasing blends across the edge.
    #[test]
    fn borders_and_soft_edges() {
        let border = Options {
            border_width: 6.0,
            border_color: MAGENTA,
            ..Options::FIRST
        };
        // A Wipe's edge half way is at x 36: the band covers 33 to 38.
        let wipe = drawn(with(SlideTransition::Wipe, border), 0.5);
        assert_eq!(at(&wipe, 32, 20), Some(BLUE));
        assert_eq!(at(&wipe, 33, 20), Some(MAGENTA));
        assert_eq!(at(&wipe, 38, 20), Some(MAGENTA));
        assert_eq!(at(&wipe, 39, 20), Some(RED));
        // Zoom from the top left corner: on its right and bottom sides only.
        let zoom = drawn(with(SlideTransition::Zoom, border), 0.5);
        assert_eq!(at(&zoom, 10, 0), Some(BLUE));
        assert_eq!(at(&zoom, 0, 10), Some(BLUE));
        assert_eq!(at(&zoom, 36, 10), Some(MAGENTA));
        assert_eq!(at(&zoom, 10, 24), Some(MAGENTA));
        // Push: on the edge between the two frames.
        let push = drawn(with(SlideTransition::Push, border), 0.5);
        assert_eq!(at(&push, 36, 0), Some(MAGENTA));
        assert_eq!(at(&push, 30, 20), Some(BLUE));
        // Clock Wipe: on both hands.
        let clock = drawn(with(SlideTransition::ClockWipe, border), 0.25);
        assert_eq!(at(&clock, 5, 24), Some(MAGENTA));
        assert_eq!(at(&clock, 36, 3), Some(MAGENTA));
        // A kind without the border has none.
        let gradient = drawn(with(SlideTransition::GradientWipe, border), 0.5);
        assert!(!gradient.as_chunks::<3>().0.contains(&MAGENTA));
        // Soft edges: the colours between the two slides' near the edge, the slides' own farther off.
        let soft = |level| {
            drawn(
                with(
                    SlideTransition::Wipe,
                    Options {
                        anti_aliasing: level,
                        ..Options::FIRST
                    },
                ),
                0.5,
            )
        };
        let hard = soft(AntiAliasing::Off);
        assert_eq!(at(&hard, 35, 20), Some(BLUE));
        assert_eq!(at(&hard, 36, 20), Some(RED));
        let high = soft(AntiAliasing::High);
        let between = |pixel: Option<[u8; 3]>| {
            pixel.is_some_and(|[r, _, b]| r > RED[2] && r < RED[0] && b > BLUE[0] && b < BLUE[2])
        };
        assert!(between(at(&high, 35, 20)) && between(at(&high, 36, 20)));
        assert_eq!(at(&high, 30, 20), Some(BLUE));
        assert_eq!(at(&high, 42, 20), Some(RED));
        // A placed frame's soft edge too (Slide), not on the frame's sides.
        let slide = drawn(
            with(
                SlideTransition::Slide,
                Options {
                    anti_aliasing: AntiAliasing::High,
                    ..Options::FIRST
                },
            ),
            0.5,
        );
        assert!(between(at(&slide, 35, 20)));
        assert_eq!(at(&slide, 20, 0), Some(BLUE));
        assert_eq!(at(&slide, 0, 20), Some(BLUE));
    }

    /// M6.1283: the page turned over shows the slide going out mirrored across the fold.
    #[test]
    fn a_page_turn_mirrors_the_page_across_its_fold() {
        let fold = 10.0;
        assert_eq!(fold_point(fold, fold_point(fold, [3.0, 7.0])), [3.0, 7.0]);
        let page = Look::plain(SlideTransition::PageTurn);
        // Half way the fold is at y = x - 12: the bottom left shows the slide coming in.
        assert_eq!(
            point(page, 0.5, FRAME, (5.5, 40.5)).map(|(side, _)| side),
            Some(Side::To)
        );
        // Above the fold, near it, the turned page: the slide going out, from a point on the other side.
        let flap = point(page, 0.5, FRAME, (30.5, 10.5));
        assert_eq!(flap, Some((Side::From, [22.5, 18.5])));
    }

    /// M6.1283: the preview's shapes cover what the renderer shows of the slide coming in. M6.1286: with the options too,
    /// over the slide [`base`] says is underneath, and the border's bands lie where the renderer draws it.
    #[test]
    fn the_preview_s_shapes_match_the_frames() {
        let inside = |points: &[[f32; 2]], [x, y]: [f32; 2]| {
            let next = points.iter().cycle().skip(1);
            let turns: Vec<f32> = points
                .iter()
                .zip(next)
                .map(|(a, b)| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]))
                .collect();
            turns.iter().all(|turn| *turn >= -1e-3) || turns.iter().all(|turn| *turn <= 1e-3)
        };
        let options = [
            Options::FIRST,
            Options {
                direction: Direction::NortheastToSouthwest,
                reverse: true,
                position: [50.0, 30.0],
                ..Options::FIRST
            },
            Options {
                direction: Direction::SouthToNorth,
                position: [-10.0, 60.0],
                ..Options::FIRST
            },
        ];
        for kind in [
            SlideTransition::Wipe,
            SlideTransition::ClockWipe,
            SlideTransition::IrisRound,
            SlideTransition::PageTurn,
        ] {
            for options in options {
                let look = Look {
                    kind,
                    options,
                    pixel: 10.0 / 11.0,
                    raster: [1.0, 1.0],
                };
                for t in [0.2, 0.5, 0.8] {
                    let parts = shapes(look, t, FRAME);
                    let over = base(look).other();
                    for (x, y) in [(10.5, 10.5), (40.5, 30.5), (60.5, 5.5), (5.5, 44.5)] {
                        let shows = point(look, t, FRAME, (x, y)).map(|(side, _)| side);
                        let drawn = parts.iter().any(|shape| {
                            shape.side == over
                                && shape.fold.is_none()
                                && inside(&shape.points, [x, y])
                        });
                        assert_eq!(
                            shows == Some(over),
                            drawn,
                            "{kind:?} {options:?} at {t} ({x}, {y})"
                        );
                    }
                }
            }
        }
        assert!(!shapes(Look::plain(SlideTransition::GradientWipe), 0.5, FRAME).is_empty());
        assert!(shapes(Look::plain(SlideTransition::Zoom), 0.5, FRAME).is_empty());
        assert_eq!(
            clip_to(
                &[[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0]],
                (0.0, 0.0, 10.0, 10.0)
            )
            .len(),
            4
        );
        // The border's bands: where the renderer draws it.
        let border = Options {
            border_width: 6.0,
            border_color: MAGENTA,
            ..Options::FIRST
        };
        for kind in [
            SlideTransition::Wipe,
            SlideTransition::ClockWipe,
            SlideTransition::IrisRound,
            SlideTransition::Zoom,
            SlideTransition::Push,
            SlideTransition::Slide,
            SlideTransition::TumbleAway,
        ] {
            let look = with(kind, border);
            let bands = border_bands(look, 0.4, FRAME);
            assert!(!bands.is_empty(), "{kind:?}");
            let rgb = drawn(look, 0.4);
            // Hard edges: all of the colour all over each band.
            assert!(
                bands.iter().flatten().all(|point| point[2] == 1.0),
                "{kind:?}"
            );
            let area = |band: &[[f32; 3]]| {
                let next = band.iter().cycle().skip(1);
                band.iter()
                    .zip(next)
                    .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                    .sum::<f32>()
                    .abs()
                    / 2.0
            };
            for band in bands.iter().filter(|band| area(band) > 4.0) {
                let (sum_x, sum_y) = band
                    .iter()
                    .fold((0.0, 0.0), |(x, y), point| (x + point[0], y + point[1]));
                let count = band.len() as f32;
                // `as` truncates; a pixel inside the frame.
                let (x, y) = ((sum_x / count) as usize, (sum_y / count) as usize);
                assert_eq!(at(&rgb, x, y), Some(MAGENTA), "{kind:?} at ({x}, {y})");
            }
            assert!(border_bands(with(kind, Options::FIRST), 0.4, FRAME).is_empty());
        }
    }

    /// The value at `[x, y]` inside the convex polygon `points` (`[x, y, value]` each), straight between its points as
    /// the preview's mesh fans it from its first point; `None` outside it.
    fn value_in(points: &[[f32; 3]], [x, y]: [f32; 2]) -> Option<f32> {
        let first = *points.first()?;
        points.windows(2).skip(1).find_map(|pair| {
            let [b, c] = *pair else {
                return None;
            };
            let det = (b[1] - c[1]) * (first[0] - c[0]) + (c[0] - b[0]) * (first[1] - c[1]);
            if det.abs() < 1e-9 {
                return None;
            }
            let wa = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / det;
            let wb = ((c[1] - first[1]) * (x - c[0]) + (first[0] - c[0]) * (y - c[1])) / det;
            let wc = 1.0 - wa - wb;
            (wa >= -1e-4 && wb >= -1e-4 && wc >= -1e-4)
                .then(|| wa * first[2] + wb * b[2] + wc * c[2])
        })
    }

    /// The colour the preview draws at `point` for a transition from RED to BLUE drawn by shapes, from the parts it
    /// draws: the slide underneath, the hard shapes, the soft edges' feathers over them, then the border's bands.
    fn preview_colour(look: Look, t: f32, [x, y]: [f32; 2]) -> [f32; 3] {
        let slide = |side: Side| match side {
            Side::From => RED,
            Side::To => BLUE,
        };
        let mix = |colour: [f32; 3], over: [u8; 3], share: f32| {
            let mut mixed = colour;
            for (value, new) in mixed.iter_mut().zip(over) {
                *value = *value * (1.0 - share) + f32::from(new) * share;
            }
            mixed
        };
        let mut colour = slide(base(look)).map(f32::from);
        let inside = |points: &[[f32; 2]]| {
            let with: Vec<[f32; 3]> = points.iter().map(|[px, py]| [*px, *py, 1.0]).collect();
            value_in(&with, [x, y]).is_some()
        };
        if let Some(shape) = shapes(look, t, FRAME)
            .iter()
            .find(|shape| shape.fold.is_none() && inside(&shape.points))
        {
            colour = slide(shape.side).map(f32::from);
        }
        // Neither the feathers nor the bands overlap: a point on the edge between two is drawn once.
        if let Some((side, share)) = feathers(look, t, FRAME)
            .iter()
            .find_map(|feather| Some((feather.side, value_in(&feather.points, [x, y])?)))
        {
            colour = mix(colour, slide(side), share);
        }
        if let Some(share) = border_bands(look, t, FRAME)
            .iter()
            .find_map(|band| value_in(band, [x, y]))
        {
            colour = mix(colour, MAGENTA, share);
        }
        colour
    }

    /// M6.1291: the preview's soft edges (Anti-Aliasing) and the border's bands with them blend as the renderer's do: a
    /// Wipe's, a Clock Wipe's and an Iris Round's edges, reversed or not, any way, at each level.
    #[test]
    fn the_preview_s_soft_edges_blend_as_the_frames_do() {
        let looks = [
            (SlideTransition::Wipe, Options::FIRST),
            (
                SlideTransition::Wipe,
                Options {
                    direction: Direction::NorthwestToSoutheast,
                    reverse: true,
                    ..Options::FIRST
                },
            ),
            (SlideTransition::ClockWipe, Options::FIRST),
            (
                SlideTransition::ClockWipe,
                Options {
                    direction: Direction::NortheastToSouthwest,
                    reverse: true,
                    ..Options::FIRST
                },
            ),
            (
                SlideTransition::IrisRound,
                Options {
                    position: [30.0, 20.0],
                    ..Options::FIRST
                },
            ),
            (
                SlideTransition::IrisRound,
                Options {
                    reverse: true,
                    ..Options::FIRST
                },
            ),
        ];
        for (kind, options) in looks {
            for level in [AntiAliasing::Low, AntiAliasing::High] {
                for border in [0.0, 6.0] {
                    // M6.1372: the band of an upright Wipe's edge steps on the frames as Encore's
                    // (`stepped_band`), which the preview does not draw.
                    if kind == SlideTransition::Wipe
                        && border > 0.0
                        && options.direction == Direction::WestToEast
                    {
                        continue;
                    }
                    let look = Look {
                        kind,
                        options: Options {
                            anti_aliasing: level,
                            border_width: border,
                            border_color: MAGENTA,
                            ..options
                        },
                        pixel: 10.0 / 11.0,
                        raster: [1.0, 1.0],
                    };
                    for t in [0.3, 0.6] {
                        let rgb = drawn(look, t);
                        assert!(!feathers(look, t, FRAME).is_empty(), "{look:?}");
                        let mut worst = 0.0_f32;
                        for y in 0..SIZE.1 {
                            for x in 0..SIZE.0 {
                                let centre = [x as f32 + 0.5, y as f32 + 0.5];
                                // The clock's hands meet in the middle, where the preview's bands overlap.
                                let middle = (centre[0] - 36.0).hypot(centre[1] - 24.0);
                                if kind == SlideTransition::ClockWipe && middle < 10.0 {
                                    continue;
                                }
                                // Not right on the edge, which the preview's shapes and bands may each take on either
                                // side (a rasterizer takes it on one).
                                if edge_distance(&look, t, FRAME, centre)
                                    .is_some_and(|distance| distance.abs() < 0.05)
                                {
                                    continue;
                                }
                                let preview = preview_colour(look, t, centre);
                                let built = at(&rgb, x, y).unwrap_or_default();
                                for (a, b) in preview.iter().zip(built) {
                                    worst = worst.max((a - f32::from(b)).abs());
                                }
                            }
                        }
                        assert!(worst <= 12.0, "{look:?} at {t}: {worst}");
                    }
                }
            }
        }
        // Hard edges have none.
        assert!(feathers(Look::plain(SlideTransition::Wipe), 0.5, FRAME).is_empty());
        // Clipping carries the share along.
        let cut = clip_to(
            &[
                [-10.0, 0.0, 0.0],
                [10.0, 0.0, 1.0],
                [10.0, 10.0, 1.0],
                [-10.0, 10.0, 0.0],
            ],
            (0.0, 0.0, 10.0, 10.0),
        );
        assert!(cut.contains(&[0.0, 0.0, 0.5]), "{cut:?}");
    }

    /// M6.1291: the preview blends a placed frame's soft edges with [`cover`], straight between the lines `Cover::bends`
    /// gives (as the renderer does to within a little), and draws the border's bands with them as the renderer does.
    #[test]
    fn the_preview_blends_a_placed_frame_s_soft_edges() {
        for kind in [
            SlideTransition::Slide,
            SlideTransition::Zoom,
            SlideTransition::Push,
            SlideTransition::Stretch,
        ] {
            let look = with(
                kind,
                Options {
                    anti_aliasing: AntiAliasing::High,
                    position: [30.0, 20.0],
                    ..Options::FIRST
                },
            );
            let layers = placed(look, 0.6, FRAME).unwrap_or_default();
            let top = layers.last().copied();
            let soft = top.and_then(|layer| Some((layer, cover(&look, &layer, FRAME)?)));
            let Some((layer, soft)) = soft else {
                panic!("{kind:?}: no soft edges");
            };
            let [across, down] = soft.bends();
            assert!(!across.is_empty(), "{kind:?}");
            let lines = |extra: &[f32]| {
                let mut lines: Vec<f32> = extra.iter().copied().chain([0.0, 1.0]).collect();
                lines.sort_by(f32::total_cmp);
                lines
            };
            let (across, down) = (lines(&across), lines(&down));
            // Straight between the lines (half way down, and half way across), the blend is the renderer's.
            let check = |u: f32, v: f32, lines: &[f32], along: bool| {
                let (value, other) = if along { (u, v) } else { (v, u) };
                let point = |at: f32| {
                    let (u, v) = if along { (at, other) } else { (other, at) };
                    layer.at((u, v)).map_or(0.0, |point| soft.at(point))
                };
                let low = lines.iter().rev().find(|line| **line <= value).copied();
                let high = lines.iter().find(|line| **line >= value).copied();
                if let (Some(low), Some(high)) = (low, high)
                    && high > low
                {
                    let straight =
                        point(low) + (point(high) - point(low)) * (value - low) / (high - low);
                    assert!(
                        (straight - point(value)).abs() < 0.05,
                        "{kind:?} at ({u}, {v}): {straight} {}",
                        point(value)
                    );
                }
            };
            for step in 0..=60 {
                let at = -0.1 + 1.2 * step as f32 / 60.0;
                check(at, 0.5, &across, true);
                check(0.5, at, &down, false);
            }
            // The renderer's pixels across the frame's soft edge mix the slides as much as it covers them.
            let rgb = drawn(look, 0.6);
            for y in 0..SIZE.1 {
                for x in 0..SIZE.0 {
                    let share = soft.at([x as f32 + 0.5, y as f32 + 0.5]);
                    if layers.len() == 2
                        && layers
                            .first()
                            .is_some_and(|under| under.corners == rect(0.0, 0.0, 72.0, 48.0))
                    {
                        let blue = f32::from(at(&rgb, x, y).unwrap_or_default()[2]);
                        let expected =
                            f32::from(RED[2]) * (1.0 - share) + f32::from(BLUE[2]) * share;
                        assert!((blue - expected).abs() <= 2.0, "{kind:?} at ({x}, {y})");
                    }
                }
            }
        }
        // Without soft edges, none.
        let hard = placed(Look::plain(SlideTransition::Slide), 0.5, FRAME).unwrap_or_default();
        assert!(
            hard.iter()
                .all(|layer| cover(&Look::plain(SlideTransition::Slide), layer, FRAME).is_none())
        );
    }

    /// M6.1338: Stretch In and Stretch Out as Encore's 1080i Blu-ray draws them: the slide's right edge comes in from 7
    /// widths to the frame's right edge (`7 - 6t`), its point `1 - t` of the way across at the frame's left edge, fading
    /// in over the first half (measured: at 0.7 from -2302.5 to 5377.5, at 0.9 from -340.9 to 3072.4).
    #[test]
    fn a_stretching_slide_comes_in_as_encores() {
        let hd = (1920.0, 1080.0);
        for kind in [SlideTransition::StretchIn, SlideTransition::StretchOut] {
            let coming = |t: f32| {
                placed(Look::plain(kind), t, hd)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|layer| layer.side == Side::To)
            };
            for (t, left, right) in [
                (0.5, -7680.0, 7680.0),
                (0.7, -2302.5, 5377.5),
                (0.9, -340.9, 3072.4),
            ] {
                let layer = coming(t);
                let [[x0, y0], [x1, _], [_, y2], _] =
                    layer.map(|layer| layer.corners).unwrap_or_default();
                assert!(
                    (x0 - left).abs() < 4.0 && (x1 - right).abs() < 4.0,
                    "{kind:?} {t}: {x0} {x1}"
                );
                assert!(y0 == 0.0 && y2 == 1080.0, "{kind:?} {t}");
                assert_eq!(layer.map(|layer| layer.opacity), Some(1.0), "{kind:?} {t}");
            }
            assert_eq!(
                coming(0.25).map(|layer| layer.opacity),
                Some(0.5),
                "{kind:?}"
            );
            assert!(coming(0.0).is_none(), "{kind:?}");
            let end = coming(1.0).map(|layer| layer.corners);
            assert_eq!(
                end,
                Some([[0.0, 0.0], [1920.0, 0.0], [1920.0, 1080.0], [0.0, 1080.0]])
            );
        }
    }

    /// M6.1338: a tumbling slide as Encore's 1080i Blu-ray draws it (measured from its outline): in the middle, as wide
    /// as a quarter's even step, its nearer edge taller and its farther one shorter by as much, mirrored in the second
    /// and third quarters.
    #[test]
    fn a_tumbling_slide_leans_as_encores() {
        let hd = (1920.0, 1080.0);
        let tumbling = |t: f32| {
            placed(Look::plain(SlideTransition::TumbleAway), t, hd)
                .unwrap_or_default()
                .into_iter()
                .find(|layer| layer.side == Side::From)
        };
        // (t, the frame's left and right, the left and right edges' heights, mirrored), Encore's.
        for (t, left, right, high_left, high_right, mirrored) in [
            (0.08, 358.0, 1560.0, 828.3, 1153.5, false),
            (0.36, 668.0, 1250.0, 786.8, 585.8, true),
            (0.6, 730.0, 1190.0, 405.7, 448.9, true),
            (0.84, 902.0, 1018.0, 183.5, 154.2, false),
        ] {
            let layer = tumbling(t);
            let corners = layer.map(|layer| layer.corners).unwrap_or_default();
            let xs = corners.map(|[x, _]| x);
            let (x0, x1) = (
                xs.iter().copied().fold(f32::INFINITY, f32::min),
                xs.iter().copied().fold(0.0, f32::max),
            );
            assert!(
                (x0 - left).abs() < 25.0 && (x1 - right).abs() < 25.0,
                "{t}: {x0} {x1}"
            );
            assert!(((x0 + x1) / 2.0 - 960.0).abs() < 0.01, "{t}");
            let height = |x: f32| {
                let ys: Vec<f32> = corners
                    .iter()
                    .filter(|[cx, _]| *cx == x)
                    .map(|[_, y]| *y)
                    .collect();
                ys.iter().copied().fold(0.0, f32::max)
                    - ys.iter().copied().fold(f32::INFINITY, f32::min)
            };
            assert!(
                (height(x0) - high_left).abs() < high_left * 0.03,
                "{t}: {}",
                height(x0)
            );
            assert!(
                (height(x1) - high_right).abs() < high_right * 0.03,
                "{t}: {}",
                height(x1)
            );
            // The slide's own top left corner: on the frame's right when its back is seen.
            assert_eq!(corners[0][0] > 960.0, mirrored, "{t}");
            // Laid evenly across: its middle in the face's middle, its quarters a quarter of the face apart.
            let across = |u: f32| layer.and_then(|layer| layer.at((u, 0.5))).map(|[x, _]| x);
            assert!(across(0.5).is_some_and(|x| (x - 960.0).abs() < 0.01), "{t}");
            let quarter = (x1 - x0) / 4.0;
            let from = if mirrored { x1 } else { x0 };
            let step = if mirrored { -quarter } else { quarter };
            assert!(
                across(0.25).is_some_and(|x| (x - (from + step)).abs() < 0.01),
                "{t}: {:?}",
                across(0.25)
            );
        }
    }

    /// M6.1338: a tumbling slide is drawn laid evenly across its face as Encore's: its left and right halves meet in
    /// the frame's middle, though its right edge is the nearer (in perspective they would meet 100 pixels to the
    /// left).
    #[test]
    fn a_tumbling_slide_is_drawn_evenly() {
        let (w, h) = (1920_usize, 1080_usize);
        let halves: Vec<u8> = (0..w * h)
            .flat_map(|at| {
                if at % w < w / 2 {
                    [0, 0, 0]
                } else {
                    [255, 255, 255]
                }
            })
            .collect();
        let under = vec![128; w * h * 3];
        let rgb = frame(
            Look::plain(SlideTransition::TumbleAway),
            &halves,
            &under,
            0.08,
            (w, h),
        );
        let row = h / 2;
        let light = |x: usize| rgb.get((row * w + x) * 3).copied().unwrap_or_default();
        let meet = (400..1500).find(|x| light(*x) > 128).unwrap_or_default();
        assert!((958..=962).contains(&meet), "{meet}");
    }

    /// M6.1347: Cube Spin's two sides as Encore's 1080i Blu-ray draws them (measured on its fields): the shared edge
    /// `t` of the way across, each side as high as the frame at the frame's edge and as high as Encore's at the shared
    /// edge, its slide's lines down where Encore's are, and between the edges a line across bent as Encore's.
    #[test]
    fn a_cube_spins_as_encores() {
        let hd = (1920.0, 1080.0);
        let sides = |t: f32| {
            let layers = placed(Look::plain(SlideTransition::CubeSpin), t, hd).unwrap_or_default();
            let side = |side| layers.iter().find(|layer| layer.side == side).copied();
            (side(Side::To), side(Side::From))
        };
        // How high the side is (over the frame) `u` of the way across its slide, from its line 67.5 rows below the
        // middle, and where that line down is.
        let high = |layer: Option<Placed>, u: f32| {
            let middle = layer.and_then(|layer| layer.at((u, 0.5)));
            let below = layer.and_then(|layer| layer.at((u, 0.5 + 67.5 / 1080.0)));
            middle
                .zip(below)
                .map(|([x, y0], [_, y1])| (x, (y1 - y0) / 67.5))
        };
        // (t, the shared edge's height on the side coming in and on the one going out), Encore's.
        for (t, coming, going) in [(0.3, 1.593, 1.338), (0.5, 1.492, 1.498), (0.7, 1.335, 1.61)] {
            let (to, from) = sides(t);
            let edge = 1920.0 * t;
            // The side coming in: its slide from `(1 - t) / 2` at the frame's left edge, as high as the frame there.
            let start = (1.0 - t) / 2.0;
            assert!(
                high(to, start).is_some_and(|(x, h)| x.abs() < 0.5 && (h - 1.0).abs() < 0.005),
                "{t}: {:?}",
                high(to, start)
            );
            assert!(
                high(to, 1.0).is_some_and(
                    |(x, h)| (x - edge).abs() < 0.5 && (h - coming).abs() < coming * 0.01
                ),
                "{t}: {:?}",
                high(to, 1.0)
            );
            // The side going out: its slide to `1 - t / 2` at the frame's right edge.
            let end = 1.0 - t / 2.0;
            assert!(
                high(from, end)
                    .is_some_and(|(x, h)| (x - 1920.0).abs() < 0.5 && (h - 1.0).abs() < 0.005),
                "{t}: {:?}",
                high(from, end)
            );
            assert!(
                high(from, 0.0).is_some_and(
                    |(x, h)| (x - edge).abs() < 0.5 && (h - going).abs() < going * 0.01
                ),
                "{t}: {:?}",
                high(from, 0.0)
            );
            // Half way across the side coming in on the frame, its depth (one over its height) half way between the
            // two ends'.
            let middle = (start + 1.0) / 2.0;
            let near = high(to, 1.0).map_or(1.0, |(_, h)| h);
            let bent = 1.0 / (1.0 - (1.0 - 1.0 / near) / 2.0);
            assert!(
                high(to, middle)
                    .is_some_and(|(x, h)| (x - edge / 2.0).abs() < 0.5 && (h - bent).abs() < 0.002),
                "{t}: {:?}",
                high(to, middle)
            );
        }
        // The slide's lines down 1/16 of its width apart, where Encore's 0.3 of the way through are (row 500).
        let (to, from) = sides(0.3);
        for (k, x) in [(6, 22.0), (8, 133.0), (12, 355.0), (15, 521.0)] {
            let at = to.and_then(|layer| layer.at((k as f32 / 16.0, 0.5)));
            assert!(
                at.is_some_and(|[ax, _]| (ax - x).abs() < 2.0),
                "{k}: {at:?}"
            );
        }
        for (k, x) in [(1, 674.0), (3, 872.0), (5, 1070.0), (10, 1564.0)] {
            let at = from.and_then(|layer| layer.at((k as f32 / 16.0, 0.5)));
            assert!(
                at.is_some_and(|[ax, _]| (ax - x).abs() < 2.0),
                "{k}: {at:?}"
            );
        }
        // At the ends, a whole slide.
        assert!(sides(0.0).1.is_some_and(
            |layer| layer.is_flat() && layer.corners == super::rect(0.0, 0.0, 1920.0, 1080.0)
        ));
        assert!(sides(1.0).0.is_some_and(
            |layer| layer.is_flat() && layer.corners == super::rect(0.0, 0.0, 1920.0, 1080.0)
        ));
    }

    /// M6.1347: Cube Spin's sides are drawn bent as Encore's: a slide's line across, 135 rows below the middle, drawn
    /// half way through lower the nearer it is to the shared edge, as high as the frame at the frame's edges.
    #[test]
    fn a_cube_spins_sides_are_drawn_bent() {
        let (w, h) = (1920_usize, 1080_usize);
        let lower: Vec<u8> = (0..w * h)
            .flat_map(|at| {
                if at / w >= 675 {
                    [255, 255, 255]
                } else {
                    [0, 0, 0]
                }
            })
            .collect();
        let rgb = frame(
            Look::plain(SlideTransition::CubeSpin),
            &lower,
            &lower,
            0.5,
            (w, h),
        );
        let light = |x: usize, y: usize| rgb.get((y * w + x) * 3).copied().unwrap_or_default();
        let first = |x: usize| (540..h).find(|y| light(x, *y) > 128).unwrap_or_default();
        // 1 / height evenly across each side, from 1 at the frame's edge to 1 / 1.494 at the shared edge.
        let row = |x: f32| {
            let across = (x - 960.0).abs() / 960.0;
            540.0 + 135.0 / (1.0 - (1.0 - 1.0 / 1.494) * (1.0 - across))
        };
        for x in [4_usize, 480, 900, 1020, 1440, 1915] {
            // `as` is exact for a column.
            let want = row(x as f32 + 0.5);
            assert!(
                (first(x) as f32 - want).abs() <= 1.5,
                "{x}: {} {want}",
                first(x)
            );
        }
    }

    /// M6.1338: a frame laid evenly between its corners is found again where it was put, on a slanting and on a
    /// mirrored one, also just outside it (as the soft edges look there); M6.1347: one laid deep too.
    #[test]
    fn an_even_frame_is_mapped_back() {
        for (corners, lay) in [
            (
                [[100.0, 40.0], [300.0, 10.0], [300.0, 250.0], [100.0, 200.0]],
                Lay::Even,
            ),
            (
                [[300.0, 10.0], [100.0, 40.0], [100.0, 200.0], [300.0, 250.0]],
                Lay::Even,
            ),
            (
                [[10.0, 20.0], [90.0, 30.0], [70.0, 80.0], [20.0, 60.0]],
                Lay::Even,
            ),
            // M6.1347: and a frame laid deep (Cube Spin's sides), its sides' middles apart.
            (
                [[100.0, 40.0], [300.0, 10.0], [300.0, 250.0], [100.0, 200.0]],
                Lay::Deep,
            ),
            (
                [
                    [-200.0, 300.0],
                    [500.0, 0.0],
                    [500.0, 1080.0],
                    [-200.0, 780.0],
                ],
                Lay::Deep,
            ),
        ] {
            let layer = Placed {
                side: Side::From,
                corners,
                opacity: 1.0,
                lay,
            };
            let map = Map::of(&layer);
            let back = map.and_then(Map::inverse);
            for (u, v) in [
                (0.0, 0.0),
                (0.5, 0.5),
                (0.25, 0.8),
                (1.0, 0.3),
                (-0.02, 1.01),
            ] {
                let point = map.and_then(|map| map.apply(u, v));
                let found = point.and_then(|[x, y]| back.and_then(|back| back.apply(x, y)));
                assert!(
                    found.is_some_and(|[fu, fv]| (fu - u).abs() < 1e-6 && (fv - v).abs() < 1e-6),
                    "{corners:?} {u} {v}: {found:?}"
                );
            }
        }
    }

    /// M6.1283: a tumbling slide turns its back (mirrored) half way and shrinks into the middle; a placed frame maps
    /// its corners where they go.
    #[test]
    fn a_tumbling_slide_turns_and_shrinks() {
        let layers =
            placed(Look::plain(SlideTransition::TumbleAway), 0.5, FRAME).unwrap_or_default();
        let tumbling = layers
            .iter()
            .find(|layer| layer.side == Side::From)
            .copied();
        let corners = tumbling.map(|layer| layer.corners);
        // Mirrored: its top left corner is on the right, half the size.
        assert_eq!(
            corners.map(|[[x, y], ..]| (x.round(), y.round())),
            Some((54.0, 12.0))
        );
        let placed_at = tumbling.and_then(|layer| layer.at((0.5, 0.5)));
        assert_eq!(
            placed_at.map(|[x, y]| (x.round(), y.round())),
            Some((36.0, 24.0))
        );
        let flat = Placed {
            side: Side::To,
            corners: [[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]],
            opacity: 1.0,
            lay: Lay::Perspective,
        };
        assert!(flat.is_flat());
        assert_eq!(flat.at((1.0, 1.0)), Some([10.0, 5.0]));
        let cube = placed(Look::plain(SlideTransition::CubeSpin), 0.5, FRAME).unwrap_or_default();
        assert!(cube.iter().all(|layer| !layer.is_flat()));
        // M6.1286: turned to go down, Push's frames keep their pictures upright: the slide coming in has its top left
        // corner at the frame's left, above.
        let down = placed(
            going(SlideTransition::Push, Direction::NorthToSouth),
            0.25,
            FRAME,
        )
        .unwrap_or_default();
        let coming = down.iter().find(|layer| layer.side == Side::To).copied();
        assert_eq!(
            coming.map(|layer| layer.corners),
            Some([[0.0, -36.0], [72.0, -36.0], [72.0, 12.0], [0.0, 12.0]])
        );
    }

    /// M6.1338: a Gradient Wipe's band is as Encore's 1080p Blu-ray's: level across the frame's shares from corner to
    /// corner, the middle of the frame turning 0.62 of the way through, spread by a fine grain (0.043 either side, half
    /// alike 0.011 of the frame apart, unlike 0.025), alike across and down in the frame's shares.
    #[test]
    fn a_gradient_wipes_band_is_encores() {
        use super::gradient_level;
        let size = (1920.0, 1080.0);
        let level = |across: f32, down: f32| gradient_level(size, (across * 1920.0, down * 1080.0));
        // Points on the way's middle line (across + down = 1), 1 / 400 of the frame apart.
        let middle: Vec<f32> = (40..360)
            .map(|step| {
                let across = step as f32 / 400.0;
                level(across, 1.0 - across)
            })
            .collect();
        let mean = middle.iter().sum::<f32>() / middle.len() as f32;
        let spread = (middle
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f32>()
            / middle.len() as f32)
            .sqrt();
        assert!((0.6..0.64).contains(&mean), "{mean}");
        assert!((0.03..0.055).contains(&spread), "{spread}");
        // Near points alike, far ones not, across as down: the grain, the level less the way's own.
        let grain =
            |across: f32, down: f32| level(across, down) - ((across + down) / 2.0).powf(0.7);
        let alike = |apart: (f32, f32)| {
            let pairs: Vec<(f32, f32)> = (0..2_000)
                .map(|step| {
                    let (across, down) = (
                        0.2 + (step % 50) as f32 * 0.01,
                        0.2 + (step / 50) as f32 * 0.0125,
                    );
                    (grain(across, down), grain(across + apart.0, down + apart.1))
                })
                .collect();
            let n = pairs.len() as f32;
            let (ma, mb) = pairs
                .iter()
                .fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
            let (cov, va, vb) = pairs.iter().fold((0.0, 0.0, 0.0), |(c, a, b), (x, y)| {
                (
                    c + (x - ma) * (y - mb),
                    a + (x - ma).powi(2),
                    b + (y - mb).powi(2),
                )
            });
            cov / (va * vb).sqrt()
        };
        for apart in [(0.004, 0.0), (0.0, 0.004)] {
            assert!(alike(apart) > 0.8, "{apart:?}: {}", alike(apart));
        }
        for apart in [(0.011, 0.0), (0.0, 0.011)] {
            assert!(
                (0.3..0.75).contains(&alike(apart)),
                "{apart:?}: {}",
                alike(apart)
            );
        }
        for apart in [(0.03, 0.0), (0.0, 0.03)] {
            assert!(alike(apart).abs() < 0.25, "{apart:?}: {}", alike(apart));
        }
        // Points it puts past the ends turn at the first or the last frame.
        assert!((0..=100).all(|step| {
            let at = step as f32 / 100.0;
            (0.0..=1.0).contains(&level(at, at)) && (0.0..=1.0).contains(&level(at, 1.0 - at))
        }));
    }

    /// Numbers that are not numbers draw the start, never a panic.
    #[test]
    fn hostile_numbers_draw_something() {
        let wild = Options {
            border_width: f32::MAX,
            position: [f32::NAN, f32::INFINITY],
            reverse: true,
            ..Options::FIRST
        };
        for kind in NEW.into_iter().chain([SlideTransition::Wipe]) {
            for look in [
                Look::plain(kind),
                Look {
                    kind,
                    options: wild,
                    pixel: f32::NAN,
                    raster: [1.0, 1.0],
                },
            ] {
                let rgb = frame(look, &filled(RED), &filled(BLUE), f32::NAN, SIZE);
                assert_eq!(rgb.len(), SIZE.0 * SIZE.1 * 3);
                let short = frame(look, &[1, 2, 3], &[], 0.5, SIZE);
                assert_eq!(short.len(), SIZE.0 * SIZE.1 * 3);
                assert!(frame(look, &[], &[], 0.5, (0, 0)).is_empty());
                let _ = shapes(look, f32::INFINITY, (0.0, 0.0));
                let _ = border_bands(look, 0.5, (0.0, 0.0));
            }
        }
    }
}
