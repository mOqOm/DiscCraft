//! Where the picture of a page of interactive graphics goes: into its buttons' states and into pieces beside them.
//!
//! The objects of a page must not overlap, and each is at least [`MIN_OBJECT_SIDE`] pixels each way. So a gap between
//! two buttons that is narrower than that is in no piece: one of the buttons takes it in. (M6.897: the picture was
//! not shown there.) Where narrow gaps meet, what is left is taken in by moving what is around it (M6.1288): a button
//! or a piece grows over it, or a new piece covers it, and the buttons and pieces in the way give way. Only pixels
//! that no button can grow to and no piece can cover stay out (four buttons around them like the blades of a
//! pinwheel).

use std::collections::BTreeSet;

/// The smallest an interactive graphics object is each way (BD-ROM: 8 to 4096 pixels; Encore refuses a build with a
/// smaller one, "Spec 9.14.4.2.2.2.1.1.1").
pub(crate) const MIN_OBJECT_SIDE: u16 = 8;

/// A rectangle of the frame: left, top, width, height.
pub(crate) type Rect = (u16, u16, u16, u16);

/// The picture: the palette ids of a frame `width` pixels wide, row by row (0: nothing is drawn).
#[derive(Clone, Copy)]
pub(crate) struct Drawn<'a> {
    /// The frame's width.
    pub(crate) width: usize,
    /// The pixels.
    pub(crate) ids: &'a [u8],
}

/// Where the picture goes ([`lay_out`]).
#[derive(Debug)]
pub(crate) struct Layout {
    /// The buttons, in their order: each as it was, or with the narrow gaps beside it.
    pub(crate) buttons: Vec<Rect>,
    /// The pieces beside them, each shrunk to what it shows.
    pub(crate) pieces: Vec<Rect>,
}

/// How often the pieces are laid out anew with a button wider ([`Grid::placed`]).
const MOST_TRIES: usize = 64;
/// How often [`Placed::repaired`] moves something.
const MOST_REPAIRS: usize = 32;
/// How many moves [`Placed::repaired`] tries in all.
const MOST_MOVES: usize = 2048;

/// Lays the picture out in the rectangles of the buttons and in pieces beside them. None overlaps another (as long as
/// the buttons do not), and the pieces are at least [`MIN_OBJECT_SIDE`] each way. All of it is in one of them, but for
/// pixels that no button can grow to and no piece can cover.
pub(crate) fn lay_out(buttons: &[Rect], drawn: Drawn<'_>) -> Layout {
    let grid = Grid::new(buttons, drawn);
    let original: Vec<Span> = buttons.iter().map(|rect| grid.span(*rect)).collect();
    let mut best = grid.placed(&original, false);
    if best.left() > 0 {
        // M6.1288: once more, with pieces giving up a side to what grows into them, and then moving what is around
        // what is left. (A page laid out in full before stays as it was.)
        let again = grid.placed(&original, true).repaired(&original);
        if again.left() < best.left() {
            best = again;
        }
    }
    best.layout(drawn)
}

impl Drawn<'_> {
    /// The frame's height.
    fn height(self) -> usize {
        self.ids.len() / self.width.max(1)
    }

    /// The pixels `x0..x1` by `y0..y1` shrunk to what they show, at least [`MIN_OBJECT_SIDE`] each way where there is
    /// the room. `None`: they show nothing.
    fn shrink(self, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Option<Rect> {
        let mut columns: Option<(usize, usize)> = None;
        let mut rows: Option<(usize, usize)> = None;
        for y in y0..y1 {
            let Some(row) = self.ids.get(y * self.width + x0..y * self.width + x1) else {
                continue;
            };
            let Some(first) = row.iter().position(|id| *id != 0) else {
                continue;
            };
            let last = row.iter().rposition(|id| *id != 0).unwrap_or(first);
            let (a, b) = columns.unwrap_or((x0 + first, x0 + last));
            columns = Some((a.min(x0 + first), b.max(x0 + last)));
            rows = Some((rows.map_or(y, |(first, _)| first), y));
        }
        let (x, width) = at_least(columns?, (x0, x1))?;
        let (y, height) = at_least(rows?, (y0, y1))?;
        Some((x, y, width, height))
    }
}

/// The pixels `first..=last` as a place and a length, grown to [`MIN_OBJECT_SIDE`] inside `lo..hi`.
fn at_least((first, last): (usize, usize), (lo, hi): (usize, usize)) -> Option<(u16, u16)> {
    let side = usize::from(MIN_OBJECT_SIDE).min(hi.saturating_sub(lo));
    let length = (last.checked_sub(first)? + 1).max(side);
    let start = first.min(hi.checked_sub(length)?).max(lo);
    Some((u16::try_from(start).ok()?, u16::try_from(length).ok()?))
}

/// The four sides of a rectangle.
#[derive(Clone, Copy)]
enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    const ALL: [Side; 4] = [Side::Left, Side::Top, Side::Right, Side::Bottom];
}

/// A rectangle of the [`Grid`]'s cells: the columns `x0..x1` and the rows `y0..y1`.
#[derive(Clone, Copy, Debug)]
struct Span {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Span {
    fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    /// The smallest span with both in it.
    fn with(self, other: Span) -> Span {
        Span {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// Whether the two have a cell in common.
    fn overlaps(&self, other: &Span) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }

    /// Whether the two have a cell in common or are side by side (corners too).
    fn touches(&self, other: &Span) -> bool {
        self.x0 <= other.x1 && other.x0 <= self.x1 && self.y0 <= other.y1 && other.y0 <= self.y1
    }

    /// The span without `other` where `other` has all of one side of it. `None`: that is not a span (or nothing).
    fn without(self, other: &Span) -> Option<Span> {
        let Span { x0, y0, x1, y1 } = self;
        if other.x0 <= x0 && other.x1 >= x1 {
            if other.y0 <= y0 && y0 < other.y1 && other.y1 < y1 {
                return Some(Span {
                    y0: other.y1,
                    ..self
                });
            }
            if y0 < other.y0 && other.y0 < y1 && y1 <= other.y1 {
                return Some(Span {
                    y1: other.y0,
                    ..self
                });
            }
        }
        if other.y0 <= y0 && other.y1 >= y1 {
            if other.x0 <= x0 && x0 < other.x1 && other.x1 < x1 {
                return Some(Span {
                    x0: other.x1,
                    ..self
                });
            }
            if x0 < other.x0 && other.x0 < x1 && x1 <= other.x1 {
                return Some(Span {
                    x1: other.x0,
                    ..self
                });
            }
        }
        None
    }
}

/// What a move in [`Placed::repaired`] keeps of what was there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// The button (its index) grows to the span.
    Button(usize),
    /// The piece (its index) grows to the span.
    Piece(usize),
    /// The span is a new piece.
    New,
}

/// A grown part of a button or a piece ([`Grid::grow`]).
struct Growth {
    /// How many pixels of the picture it takes in.
    shown: usize,
    /// The part with what it takes in.
    wider: Span,
    /// The pieces that give up a side to it: their index and what they keep.
    cuts: Vec<(usize, Span)>,
}

/// The buttons, some of them wider, and the pieces beside them ([`Grid::place`]).
#[derive(Clone)]
struct Placed {
    buttons: Vec<Span>,
    pieces: Vec<Span>,
    /// What they leave.
    grid: Grid,
}

impl Placed {
    /// How many pixels of the picture are in no button and no piece.
    fn left(&self) -> usize {
        let cells = self.grid.taken.iter().zip(&self.grid.shown);
        cells
            .map(|(taken, shown)| if *taken { 0 } else { *shown })
            .sum()
    }

    /// The rectangles, the pieces shrunk to what they show.
    fn layout(&self, drawn: Drawn<'_>) -> Layout {
        let mut pieces: Vec<Rect> = self
            .pieces
            .iter()
            .filter_map(|piece| drawn.shrink(self.grid.pixels(*piece)))
            .collect();
        pieces.sort_unstable_by_key(|(x, y, ..)| (*y, *x));
        Layout {
            buttons: self
                .buttons
                .iter()
                .map(|span| self.grid.rect(*span))
                .collect(),
            pieces,
        }
    }

    /// M6.1288: what is left taken in by moves, each the one that leaves the least (then with the fewest pieces) of
    /// all that leave less: for each cell left, a button or a piece beside it grows over it, or a new piece of the
    /// least size covers it. What is in the way gives way: a piece loses the side the move takes (or goes), a button
    /// goes back towards its `original` rectangle (never past it), and what that frees is laid out again.
    fn repaired(mut self, original: &[Span]) -> Placed {
        let mut moves = 0;
        for _ in 0..MOST_REPAIRS {
            let left = self.left();
            if left == 0 {
                break;
            }
            let mut better: Option<Placed> = None;
            'cells: for cell in self.grid.left_cells() {
                for (keep, span) in self.moves(cell) {
                    if moves == MOST_MOVES {
                        break 'cells;
                    }
                    moves += 1;
                    let Some(moved) = self.moved(original, keep, span) else {
                        continue;
                    };
                    let bar = better
                        .as_ref()
                        .map_or((left, 0), |best| (best.left(), best.pieces.len()));
                    let fewer = better.is_some() && moved.pieces.len() < bar.1;
                    if moved.left() < bar.0 || (moved.left() == bar.0 && fewer) {
                        better = Some(moved);
                    }
                }
            }
            match better {
                Some(moved) => self = moved,
                None => break,
            }
        }
        self
    }

    /// The moves that take in `cell`: what grows (or is new) and to what.
    fn moves(&self, cell: Span) -> Vec<(Keep, Span)> {
        let mut found = Vec::new();
        for (index, button) in self.buttons.iter().enumerate() {
            if button.touches(&cell) {
                found.push((Keep::Button(index), button.with(cell)));
            }
        }
        for (index, piece) in self.pieces.iter().enumerate() {
            if piece.touches(&cell) {
                found.push((Keep::Piece(index), piece.with(cell)));
            }
        }
        for (x0, x1) in around(&self.grid.xs, cell.x0) {
            for (y0, y1) in around(&self.grid.ys, cell.y0) {
                found.push((Keep::New, Span { x0, y0, x1, y1 }));
            }
        }
        found
    }

    /// The layout with `span` for what `keep` says and the rest laid out again around it. `None`: a button's
    /// `original` rectangle is in the way.
    fn moved(&self, original: &[Span], keep: Keep, span: Span) -> Option<Placed> {
        let mut buttons = self.buttons.clone();
        for (index, button) in buttons.iter_mut().enumerate() {
            if keep == Keep::Button(index) {
                *button = span;
                continue;
            }
            let original = original.get(index)?;
            if span.overlaps(original) {
                return None;
            }
            if span.overlaps(button) {
                *button = give_way(*button, *original, span, &self.grid)?;
            }
        }
        let mut pieces = Vec::with_capacity(self.pieces.len() + 1);
        for (index, piece) in self.pieces.iter().enumerate() {
            if keep == Keep::Piece(index) {
                continue;
            }
            if !span.overlaps(piece) {
                pieces.push(*piece);
            } else if let Some(rest) = piece.without(&span)
                && self.grid.fits(rest)
            {
                pieces.push(rest);
            }
        }
        if !matches!(keep, Keep::Button(_)) {
            pieces.push(span);
        }
        let mut grid = self.grid.cleared();
        for span in buttons.iter().chain(&pieces) {
            grid.take(*span);
        }
        Some(grid.place(buttons, pieces, true))
    }
}

/// The largest part of `button` (a button's span grown from `original`) that has all of `original` and nothing of
/// `span`. `None`: there is none.
fn give_way(button: Span, original: Span, span: Span, grid: &Grid) -> Option<Span> {
    let parts = [
        (span.x0 >= original.x1).then_some(Span {
            x1: button.x1.min(span.x0),
            ..button
        }),
        (span.x1 <= original.x0).then_some(Span {
            x0: button.x0.max(span.x1),
            ..button
        }),
        (span.y0 >= original.y1).then_some(Span {
            y1: button.y1.min(span.y0),
            ..button
        }),
        (span.y1 <= original.y0).then_some(Span {
            y0: button.y0.max(span.y1),
            ..button
        }),
    ];
    let mut best: Option<(usize, Span)> = None;
    for part in parts.into_iter().flatten() {
        let (width, height) = grid.size(part);
        if best.is_none_or(|(most, _)| width * height > most) {
            best = Some((width * height, part));
        }
    }
    best.map(|(_, part)| part)
}

/// The ranges of `sides` with cell `at` in them that are just [`MIN_OBJECT_SIDE`] pixels long (or the least over
/// that): the first cell and the end.
fn around(sides: &[usize], at: usize) -> Vec<(usize, usize)> {
    let least = usize::from(MIN_OBJECT_SIDE);
    let side = |index: usize| sides.get(index).copied().unwrap_or(0);
    let last = sides.len().saturating_sub(1);
    let mut found = Vec::new();
    for first in (0..=at).rev() {
        let end = (at + 1..=last).find(|end| side(*end).saturating_sub(side(first)) >= least);
        found.extend(end.map(|end| (first, end)));
        if side(at + 1).saturating_sub(side(first)) >= least {
            break;
        }
    }
    found
}

/// A part of a button or of a piece that takes in what is beside it.
struct Taking {
    /// How many pixels of the picture that is.
    shown: usize,
    /// Which one: the buttons, then the pieces.
    index: usize,
    /// The part of it.
    part: Span,
    /// The part with what it takes in.
    wider: Span,
    /// The pieces that give up a side to it: their index and what they keep.
    cuts: Vec<(usize, Span)>,
}

/// The frame cut at every side of the buttons.
#[derive(Clone)]
struct Grid {
    /// The columns' sides, from 0 to the frame's width.
    xs: Vec<usize>,
    /// The rows' sides, from 0 to the frame's height.
    ys: Vec<usize>,
    /// Whether each cell is in a button or in a piece, row by row.
    taken: Vec<bool>,
    /// How many pixels of the picture each cell has.
    shown: Vec<usize>,
}

impl Grid {
    fn new(buttons: &[Rect], drawn: Drawn<'_>) -> Self {
        let (width, height) = (drawn.width, drawn.height());
        let mut xs = BTreeSet::from([0, width]);
        let mut ys = BTreeSet::from([0, height]);
        for &(x, y, w, h) in buttons {
            let (x, y) = (usize::from(x), usize::from(y));
            xs.extend([x.min(width), (x + usize::from(w)).min(width)]);
            ys.extend([y.min(height), (y + usize::from(h)).min(height)]);
        }
        let (xs, ys) = (Vec::from_iter(xs), Vec::from_iter(ys));
        let (columns, rows) = (xs.len() - 1, ys.len() - 1);
        let mut shown = vec![0_usize; columns * rows];
        for (row, top) in ys.windows(2).enumerate() {
            for y in top[0]..top[1] {
                for (column, side) in xs.windows(2).enumerate() {
                    let pixels = drawn.ids.get(y * width + side[0]..y * width + side[1]);
                    let count = pixels.map_or(0, |ids| ids.iter().filter(|id| **id != 0).count());
                    if let Some(cell) = shown.get_mut(row * columns + column) {
                        *cell += count;
                    }
                }
            }
        }
        Self {
            taken: vec![false; columns * rows],
            xs,
            ys,
            shown,
        }
    }

    fn columns(&self) -> usize {
        self.xs.len() - 1
    }

    fn rows(&self) -> usize {
        self.ys.len() - 1
    }

    /// The cells of a button's rectangle.
    fn span(&self, (x, y, width, height): Rect) -> Span {
        let at = |sides: &[usize], place: usize| sides.partition_point(|side| *side < place);
        let (x, y) = (usize::from(x), usize::from(y));
        let (columns, rows) = (self.columns(), self.rows());
        Span {
            x0: at(&self.xs, x).min(columns),
            y0: at(&self.ys, y).min(rows),
            x1: at(&self.xs, x + usize::from(width)).min(columns),
            y1: at(&self.ys, y + usize::from(height)).min(rows),
        }
    }

    /// The pixels of `span`: left, top, right, bottom.
    fn pixels(&self, span: Span) -> (usize, usize, usize, usize) {
        let at = |sides: &[usize], index: usize| sides.get(index).copied().unwrap_or(0);
        (
            at(&self.xs, span.x0),
            at(&self.ys, span.y0),
            at(&self.xs, span.x1),
            at(&self.ys, span.y1),
        )
    }

    /// The pixels of `span` as a rectangle.
    fn rect(&self, span: Span) -> Rect {
        let (x0, y0, x1, y1) = self.pixels(span);
        let short = |length: usize| u16::try_from(length).unwrap_or(u16::MAX);
        (
            short(x0),
            short(y0),
            short(x1.saturating_sub(x0)),
            short(y1.saturating_sub(y0)),
        )
    }

    /// The cells of `span`.
    fn cells(&self, span: Span) -> impl Iterator<Item = usize> + use<> {
        let columns = self.columns();
        (span.y0..span.y1).flat_map(move |y| (span.x0..span.x1).map(move |x| y * columns + x))
    }

    fn take(&mut self, span: Span) {
        for cell in self.cells(span) {
            if let Some(taken) = self.taken.get_mut(cell) {
                *taken = true;
            }
        }
    }

    /// How many pixels of the picture the cells of `span` have. `None`: one of them is taken.
    fn free(&self, span: Span) -> Option<usize> {
        self.cells(span).try_fold(0, |sum, cell| {
            let taken = self.taken.get(cell).copied().unwrap_or(true);
            (!taken).then(|| sum + self.shown.get(cell).copied().unwrap_or(0))
        })
    }

    /// How many pixels of the picture the cells of `span` have that are not taken.
    fn left(&self, span: Span) -> usize {
        let free = |cell: &usize| !self.taken.get(*cell).copied().unwrap_or(true);
        let cells = self.cells(span).filter(free);
        cells.filter_map(|cell| self.shown.get(cell)).sum()
    }

    /// The cells along one side of `span`, one deep. `None`: the frame ends there.
    fn along(&self, span: Span, side: Side) -> Option<Span> {
        let Span { x0, y0, x1, y1 } = span;
        let (x0, y0, x1, y1) = match side {
            Side::Left => (x0.checked_sub(1)?, y0, x0, y1),
            Side::Top => (x0, y0.checked_sub(1)?, x1, y0),
            Side::Right => (x1, y0, Some(x1 + 1).filter(|x| *x <= self.columns())?, y1),
            Side::Bottom => (x0, y1, x1, Some(y1 + 1).filter(|y| *y <= self.rows())?),
        };
        Some(Span { x0, y0, x1, y1 })
    }

    /// How many pixels `span` has each way.
    fn size(&self, span: Span) -> (usize, usize) {
        let (x0, y0, x1, y1) = self.pixels(span);
        (x1.saturating_sub(x0), y1.saturating_sub(y0))
    }

    /// Whether `span` is a piece's size: at least [`MIN_OBJECT_SIDE`] each way.
    fn fits(&self, span: Span) -> bool {
        let (width, height) = self.size(span);
        let least = usize::from(MIN_OBJECT_SIDE);
        width >= least && height >= least
    }

    /// The same cells with none of them taken.
    fn cleared(&self) -> Grid {
        Grid {
            xs: self.xs.clone(),
            ys: self.ys.clone(),
            taken: vec![false; self.taken.len()],
            shown: self.shown.clone(),
        }
    }

    /// The cells with some of the picture that are not taken, row by row.
    fn left_cells(&self) -> Vec<Span> {
        let columns = self.columns().max(1);
        let cells = self.taken.iter().zip(&self.shown).enumerate();
        cells
            .filter(|(_, (taken, shown))| !**taken && **shown > 0)
            .map(|(cell, _)| {
                let (x, y) = (cell % columns, cell / columns);
                Span {
                    x0: x,
                    y0: y,
                    x1: x + 1,
                    y1: y + 1,
                }
            })
            .collect()
    }

    /// The buttons from their `original` spans, with the narrow gaps closed, and the pieces beside them, laid out
    /// [`MOST_TRIES`] times at most, with a button wider each time; the layout that leaves the least. With `cut`,
    /// a piece gives up a side to what grows into it ([`Grid::grow`]).
    fn placed(&self, original: &[Span], cut: bool) -> Placed {
        let mut grid = self.clone();
        let mut buttons = original.to_vec();
        for button in &buttons {
            grid.take(*button);
        }
        grid.close_gaps(&mut buttons);
        let mut placed = grid.clone().place(buttons.clone(), Vec::new(), cut);
        let mut best = placed.clone();
        for _ in 0..MOST_TRIES {
            // Something is left: once more, with the button beside it wider.
            let Some((index, wider)) = grid.wider_button(&buttons, &placed) else {
                break;
            };
            grid.take(wider);
            if let Some(button) = buttons.get_mut(index) {
                *button = wider;
            }
            placed = grid.clone().place(buttons.clone(), Vec::new(), cut);
            if placed.left() < best.left() {
                best = placed.clone();
            }
        }
        best
    }

    /// Every button takes in what is between it and the next one (or the frame's side) where that is narrower than a
    /// piece can be and the page draws something there.
    fn close_gaps(&mut self, buttons: &mut [Span]) {
        let least = usize::from(MIN_OBJECT_SIDE);
        let mut grown = true;
        while grown {
            grown = false;
            for button in buttons.iter_mut() {
                for side in Side::ALL {
                    let (mut wider, mut shown) = (*button, 0);
                    while let Some(strip) = self.along(wider, side)
                        && let Some(pixels) = self.free(strip)
                    {
                        wider = wider.with(strip);
                        shown += pixels;
                    }
                    let (before, after) = (self.size(*button), self.size(wider));
                    if shown > 0 && after.0 - before.0 < least && after.1 - before.1 < least {
                        *button = wider;
                        self.take(wider);
                        grown = true;
                    }
                }
            }
        }
    }

    /// More pieces beside `buttons` and `pieces` (all taken): the largest first, and then what is left in those and in
    /// the buttons.
    fn place(mut self, mut buttons: Vec<Span>, mut pieces: Vec<Span>, cut: bool) -> Placed {
        while let Some(piece) = self.largest_piece() {
            self.take(piece);
            pieces.push(piece);
        }
        self.take_the_rest_in(&mut buttons, &mut pieces, cut);
        Placed {
            buttons,
            pieces,
            grid: self,
        }
    }

    /// The button that takes in the most of what `placed` left, made less than [`MIN_OBJECT_SIDE`] wider or higher
    /// for it. `None`: nothing is left beside a button.
    fn wider_button(&self, buttons: &[Span], placed: &Placed) -> Option<(usize, Span)> {
        let least = usize::from(MIN_OBJECT_SIDE);
        let mut best: Option<(usize, usize, Span)> = None;
        for (index, button) in buttons.iter().enumerate() {
            let before = self.size(*button);
            for side in Side::ALL {
                let (mut wider, mut left) = (*button, 0);
                while let Some(strip) = self.along(wider, side)
                    && self.free(strip).is_some()
                {
                    wider = wider.with(strip);
                    let after = self.size(wider);
                    if after.0 - before.0 >= least || after.1 - before.1 >= least {
                        break;
                    }
                    left += placed.grid.left(strip);
                    if left > best.map_or(0, |(most, ..)| most) {
                        best = Some((left, index, wider));
                    }
                }
            }
        }
        best.map(|(_, index, wider)| (index, wider))
    }

    /// The free rectangle that shows the most of the picture, at least [`MIN_OBJECT_SIDE`] each way. `None`: there is
    /// none that shows something.
    fn largest_piece(&self) -> Option<Span> {
        let least = usize::from(MIN_OBJECT_SIDE);
        let mut best: Option<(usize, Span)> = None;
        for y0 in 0..self.rows() {
            // What each column shows from `y0` down, while all of it is free.
            let mut columns = vec![Some(0_usize); self.columns()];
            for y1 in y0 + 1..=self.rows() {
                for (x, column) in columns.iter_mut().enumerate() {
                    let cell = Span {
                        x0: x,
                        y0: y1 - 1,
                        x1: x + 1,
                        y1,
                    };
                    *column = column.and_then(|shown| Some(shown + self.free(cell)?));
                }
                if columns.iter().all(Option::is_none) {
                    // Nothing further down is free from `y0`.
                    break;
                }
                let mut x0 = 0;
                for run in columns.chunk_by(|a, b| a.is_some() == b.is_some()) {
                    let x1 = x0 + run.len();
                    let span = Span { x0, y0, x1, y1 };
                    let shown = run.iter().flatten().sum::<usize>();
                    let (width, height) = self.size(span);
                    let wanted = shown > best.map_or(0, |(most, _)| most);
                    if wanted && width >= least && height >= least {
                        best = Some((shown, span));
                    }
                    x0 = x1;
                }
            }
        }
        best.map(|(_, span)| span)
    }

    /// What is in no piece yet goes to the button, the piece or the part of a piece beside it that takes in the most of
    /// it: a piece is cut in up to three for that. With `cut`, pieces in the way give up a side ([`Grid::grow`]).
    fn take_the_rest_in(&mut self, buttons: &mut [Span], pieces: &mut Vec<Span>, cut: bool) {
        while let Some(taking) = self.best_taking(buttons, pieces, cut) {
            for (index, rest) in &taking.cuts {
                if let Some(piece) = pieces.get_mut(*index) {
                    *piece = *rest;
                }
            }
            self.take(taking.wider);
            if let Some(button) = buttons.get_mut(taking.index) {
                *button = taking.wider;
                continue;
            }
            let Some(piece) = pieces.get_mut(taking.index - buttons.len()) else {
                return;
            };
            let (whole, part) = (std::mem::replace(piece, taking.wider), taking.part);
            let others = [
                Span {
                    x1: part.x0,
                    ..whole
                },
                Span {
                    x0: part.x1,
                    ..whole
                },
                Span {
                    y1: part.y0,
                    ..whole
                },
                Span {
                    y0: part.y1,
                    ..whole
                },
            ];
            pieces.extend(others.iter().filter(|span| !span.is_empty()));
        }
    }

    /// The button, the piece or the part of one that takes in the most of what is left beside it.
    fn best_taking(&self, buttons: &[Span], pieces: &[Span], cut: bool) -> Option<Taking> {
        let cells = self.taken.iter().zip(&self.shown);
        if !cells.into_iter().any(|(taken, shown)| !taken && *shown > 0) {
            // Nothing is left.
            return None;
        }
        let mut best: Option<Taking> = None;
        let mut look = |index: usize, part: Span, side: Side| {
            let growing = index.checked_sub(buttons.len());
            let Some(growth) = self.grow(part, side, pieces, growing, cut) else {
                return;
            };
            if growth.shown > best.as_ref().map_or(0, |best| best.shown) {
                best = Some(Taking {
                    shown: growth.shown,
                    index,
                    part,
                    wider: growth.wider,
                    cuts: growth.cuts,
                });
            }
        };
        for (index, span) in buttons.iter().chain(pieces).enumerate() {
            for side in Side::ALL {
                look(index, *span, side);
            }
        }
        for (index, piece) in pieces.iter().enumerate() {
            let index = buttons.len() + index;
            for (x0, x1) in self.parts(&self.xs, piece.x0, piece.x1) {
                let part = Span { x0, x1, ..*piece };
                look(index, part, Side::Top);
                look(index, part, Side::Bottom);
            }
            for (y0, y1) in self.parts(&self.ys, piece.y0, piece.y1) {
                let part = Span { y0, y1, ..*piece };
                look(index, part, Side::Left);
                look(index, part, Side::Right);
            }
        }
        best
    }

    /// `part` of a button or of a piece (`growing`: its index among the `pieces`) grown on `side` strip by strip until
    /// it takes in some of the picture. With `cut`, pieces in the strip give it up ([`Grid::cut_into`]). `None`:
    /// something is in the way first, or the frame ends.
    fn grow(
        &self,
        part: Span,
        side: Side,
        pieces: &[Span],
        growing: Option<usize>,
        cut: bool,
    ) -> Option<Growth> {
        let mut growth = Growth {
            shown: 0,
            wider: part,
            cuts: Vec::new(),
        };
        while growth.shown == 0 {
            let strip = self.along(growth.wider, side)?;
            growth.shown = match self.free(strip) {
                Some(shown) => shown,
                None if cut => self.cut_into(strip, side, pieces, growing, &mut growth.cuts)?,
                None => return None,
            };
            growth.wider = growth.wider.with(strip);
        }
        Some(growth)
    }

    /// M6.1288: how many pixels of the picture the free cells of `strip` have, when the pieces in the rest of it give it
    /// up: each lies across the strip and stays a piece's size without it (their cuts so far in `cuts`, as the index
    /// and what the piece keeps). `None`: a button, the `growing` piece or a piece that cannot give it up is there.
    fn cut_into(
        &self,
        strip: Span,
        side: Side,
        pieces: &[Span],
        growing: Option<usize>,
        cuts: &mut Vec<(usize, Span)>,
    ) -> Option<usize> {
        let before = cuts.clone();
        let now = |index: usize, piece: Span| {
            let cut = before.iter().find(|(cut, _)| *cut == index);
            cut.map_or(piece, |(_, rest)| *rest)
        };
        let columns = self.columns().max(1);
        let mut shown = 0;
        for cell in self.cells(strip) {
            if !self.taken.get(cell).copied().unwrap_or(true) {
                shown += self.shown.get(cell).copied().unwrap_or(0);
                continue;
            }
            let (x, y) = (cell % columns, cell / columns);
            let at = Span {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            };
            let (index, piece) = pieces
                .iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != growing)
                .map(|(index, piece)| (index, now(index, *piece)))
                .find(|(_, piece)| piece.overlaps(&at))?;
            let (across, rest) = match side {
                Side::Top => (
                    piece.x0 >= strip.x0 && piece.x1 <= strip.x1,
                    Span {
                        y1: strip.y0,
                        ..piece
                    },
                ),
                Side::Bottom => (
                    piece.x0 >= strip.x0 && piece.x1 <= strip.x1,
                    Span {
                        y0: strip.y1,
                        ..piece
                    },
                ),
                Side::Left => (
                    piece.y0 >= strip.y0 && piece.y1 <= strip.y1,
                    Span {
                        x1: strip.x0,
                        ..piece
                    },
                ),
                Side::Right => (
                    piece.y0 >= strip.y0 && piece.y1 <= strip.y1,
                    Span {
                        x0: strip.x1,
                        ..piece
                    },
                ),
            };
            if !across || rest.is_empty() || !self.fits(rest) {
                return None;
            }
            match cuts.iter_mut().find(|(cut, _)| *cut == index) {
                Some(entry) => entry.1 = rest,
                None => cuts.push((index, rest)),
            }
        }
        Some(shown)
    }

    /// The parts of `from..to` between two of the `sides` that are a piece's size and leave that or nothing on both
    /// sides.
    fn parts(&self, sides: &[usize], from: usize, to: usize) -> Vec<(usize, usize)> {
        let at = |index: usize| sides.get(index).copied().unwrap_or(0);
        let enough = |a: usize, b: usize| at(b).saturating_sub(at(a)) >= MIN_OBJECT_SIDE.into();
        let mut found = Vec::new();
        for a in (from..to).filter(|a| *a == from || enough(from, *a)) {
            let ends = (a + 1..=to).filter(|b| *b == to || enough(*b, to));
            found.extend(ends.filter(|b| enough(a, *b)).map(|b| (a, b)));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawn, Layout, MIN_OBJECT_SIDE, Rect, lay_out};

    /// How many drawn pixels are in no rectangle; panics when two overlap, one is too small or is outside.
    fn left_out(layout: &Layout, drawn: Drawn<'_>) -> usize {
        let mut covered = vec![false; drawn.ids.len()];
        let least = MIN_OBJECT_SIDE;
        for &(x, y, width, height) in layout.buttons.iter().chain(&layout.pieces) {
            assert!(width >= least && height >= least, "{layout:?}");
            for row in usize::from(y)..usize::from(y + height) {
                for col in usize::from(x)..usize::from(x + width) {
                    assert!(col < drawn.width, "{layout:?}");
                    let pixel = &mut covered[row * drawn.width + col];
                    assert!(!*pixel, "two overlap at {col},{row}: {layout:?}");
                    *pixel = true;
                }
            }
        }
        let pixels = drawn.ids.iter().zip(&covered);
        pixels.filter(|(id, in_one)| **id != 0 && !**in_one).count()
    }

    /// A line one pixel high above the buttons grows to a piece's size, and one in the gap of 3 pixels between two
    /// buttons is in one of them (it was left out).
    #[test]
    fn a_line_in_a_narrow_gap_is_in_a_button() {
        let width = 64;
        let mut ids = vec![0_u8; width * 40];
        for x in 0..width {
            ids[2 * width + x] = 1;
        }
        for y in 10..30 {
            ids[y * width + 21] = 1;
        }
        let drawn = Drawn { width, ids: &ids };
        let layout = lay_out(&[(0, 10, 20, 20), (23, 10, 20, 20)], drawn);
        assert_eq!(left_out(&layout, drawn), 0);
        assert_eq!(layout.buttons, [(0, 10, 23, 20), (23, 10, 20, 20)]);
        assert_eq!(layout.pieces, [(0, 2, 64, 8)]);
    }

    /// Where nothing is drawn beside the buttons they stay as they are, and there is no piece.
    #[test]
    fn an_empty_gap_stays_empty() {
        let width = 64;
        let mut ids = vec![0_u8; width * 40];
        ids[15 * width + 5] = 1;
        let buttons = [(0, 10, 20, 20), (23, 10, 20, 20)];
        let layout = lay_out(&buttons, Drawn { width, ids: &ids });
        assert_eq!(layout.buttons, buttons);
        assert!(layout.pieces.is_empty());
    }

    /// How many drawn pixels outside the buttons no rectangle can have: no square of [`MIN_OBJECT_SIDE`] free of the
    /// buttons covers them, and no button grows to them without meeting another.
    fn could_not_be_shown(buttons: &[Rect], drawn: Drawn<'_>) -> usize {
        let (width, height) = (drawn.width, drawn.ids.len() / drawn.width);
        let side = usize::from(MIN_OBJECT_SIDE);
        let mut inside = vec![0_usize; width * height];
        for &(x, y, w, h) in buttons {
            for row in usize::from(y)..usize::from(y + h) {
                for col in usize::from(x)..usize::from(x + w) {
                    inside[row * width + col] = 1;
                }
            }
        }
        // Sums over the rectangles from the top left corner: of the pixels in buttons, then of the free squares.
        let sums = |cells: &[usize], width: usize, height: usize| {
            let mut sums = vec![0_usize; (width + 1) * (height + 1)];
            for row in 0..height {
                for col in 0..width {
                    sums[(row + 1) * (width + 1) + col + 1] = cells[row * width + col]
                        + sums[row * (width + 1) + col + 1]
                        + sums[(row + 1) * (width + 1) + col]
                        - sums[row * (width + 1) + col];
                }
            }
            sums
        };
        let sum = |sums: &[usize], width: usize, (x0, y0, x1, y1): (usize, usize, usize, usize)| {
            sums[y1 * (width + 1) + x1] + sums[y0 * (width + 1) + x0]
                - sums[y0 * (width + 1) + x1]
                - sums[y1 * (width + 1) + x0]
        };
        let in_buttons = sums(&inside, width, height);
        let (across, down) = (width - side + 1, height - side + 1);
        let mut free = vec![0_usize; across * down];
        for row in 0..down {
            for col in 0..across {
                let square = (col, row, col + side, row + side);
                free[row * across + col] = usize::from(sum(&in_buttons, width, square) == 0);
            }
        }
        let free_squares = sums(&free, across, down);
        let mut count = 0;
        for row in 0..height {
            for col in 0..width {
                if drawn.ids[row * width + col] == 0 || inside[row * width + col] == 1 {
                    continue;
                }
                let corners = (
                    col.saturating_sub(side - 1),
                    row.saturating_sub(side - 1),
                    col.min(across - 1) + 1,
                    row.min(down - 1) + 1,
                );
                if sum(&free_squares, across, corners) > 0 {
                    continue;
                }
                let grows = buttons.iter().enumerate().any(|(index, &(x, y, w, h))| {
                    let (x, y, w, h) = (
                        usize::from(x),
                        usize::from(y),
                        usize::from(w),
                        usize::from(h),
                    );
                    let (x0, y0) = (x.min(col), y.min(row));
                    let (x1, y1) = ((x + w).max(col + 1), (y + h).max(row + 1));
                    buttons
                        .iter()
                        .enumerate()
                        .all(|(other, &(ox, oy, ow, oh))| {
                            let (ox, oy) = (usize::from(ox), usize::from(oy));
                            let (ow, oh) = (usize::from(ow), usize::from(oh));
                            other == index || x1 <= ox || ox + ow <= x0 || y1 <= oy || oy + oh <= y0
                        })
                });
                count += usize::from(!grows);
            }
        }
        count
    }

    /// M6.1288: three buttons on a panel, two of them below the third. The right one grows up to the top one, and the
    /// strip 3 pixels high between the top one and the piece below it was left out (81 pixels): the right button now
    /// takes in that piece and the strip.
    #[test]
    fn a_strip_beside_a_grown_button_is_taken_in() {
        let width = 154;
        let ids = vec![1_u8; width * 62];
        let drawn = Drawn { width, ids: &ids };
        let layout = lay_out(&[(98, 35, 56, 26), (0, 32, 65, 30), (71, 0, 60, 29)], drawn);
        assert_eq!(left_out(&layout, drawn), 0, "{layout:?}");
    }

    /// M6.1288: four buttons around a square of 4 x 4 pixels like the blades of a pinwheel, each a little past it. No
    /// button can grow over it without meeting the next one and no piece fits in it, so it is all that is left out.
    #[test]
    fn a_pinwheel_leaves_its_hub_out() {
        let width = 48;
        let ids = vec![1_u8; width * 48];
        let drawn = Drawn { width, ids: &ids };
        let buttons = [
            (0, 0, 24, 20),
            (24, 0, 24, 24),
            (20, 24, 28, 24),
            (0, 20, 20, 28),
        ];
        let layout = lay_out(&buttons, drawn);
        assert_eq!(could_not_be_shown(&buttons, drawn), 16);
        assert_eq!(left_out(&layout, drawn), 16, "{layout:?}");
    }

    /// A panel over a small frame, with up to 8 buttons a few pixels apart or a few pixels off: all of it is in the
    /// buttons and the pieces but what no rectangle can have, however the buttons lie (M6.1288: 6 pixels in one of the
    /// 400; 589 pixels in 25 were left out before).
    #[test]
    fn all_of_a_panel_is_shown() {
        let mut state = 20_261_213_u32;
        let mut random = |below: u16| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            u16::try_from((state >> 16) % u32::from(below)).unwrap_or(0)
        };
        let (width, height) = (240_u16, 160_u16);
        let ids = vec![1_u8; usize::from(width) * usize::from(height)];
        let drawn = Drawn {
            width: usize::from(width),
            ids: &ids,
        };
        let (mut sum, mut most) = (0, 0);
        for _ in 0..400 {
            let mut buttons: Vec<Rect> = Vec::new();
            for _ in 0..60 {
                let (w, h) = (8 + random(60), 8 + random(30));
                let rect = match buttons.get(usize::from(random(12))) {
                    Some(&(x, y, w0, _)) if random(2) == 0 => (
                        x + w0 + random(12),
                        (y + 6).saturating_sub(random(12)),
                        w,
                        h,
                    ),
                    Some(&(x, y, _, h0)) => (
                        (x + 6).saturating_sub(random(12)),
                        y + h0 + random(12),
                        w,
                        h,
                    ),
                    None => (random(width), random(height), w, h),
                };
                let (x, y, w, h) = rect;
                let apart = buttons
                    .iter()
                    .all(|b| x + w <= b.0 || b.0 + b.2 <= x || y + h <= b.1 || b.1 + b.3 <= y);
                if apart && x + w <= width && y + h <= height && buttons.len() < 8 {
                    buttons.push(rect);
                }
            }
            let layout = lay_out(&buttons, drawn);
            let left = left_out(&layout, drawn);
            if left > 0 {
                assert_eq!(
                    left,
                    could_not_be_shown(&buttons, drawn),
                    "{buttons:?}: {layout:?}"
                );
            }
            sum += left;
            most = most.max(layout.pieces.len());
        }
        assert_eq!(sum, 6);
        assert!(most <= 30, "{most} pieces");
    }
}
