//! M6.1300: a show's pieces, each rendered on its own, as Encore renders a slideshow (docs/encore-behavior.md 9.10): each
//! transition between two slides, and each slide that pans or zooms (its frames between its transitions). A slide that
//! stands still is not drawn: its frames are its picture.
//!
//! A piece's key is made of what its frames are drawn from and nothing else: each frame's recipe ([`super::Recipe`])
//! with the slides it shows as their pictures (the file, how it is fitted, its alpha) and where they are in their
//! motion, the transition with its options, and the canvas. So a change to one slide changes the keys of the pieces Encore draws
//! again and no other: a transition the piece at its cut (the tiles before and after it), a slide's pan and zoom its own
//! piece and the transitions on its two sides, a still slide's length none. When a show has been rendered, a marker of
//! each of its pieces is left in the build's cache ([`piece_name`]), and a slide's tile is rendered when the markers of
//! its pieces are there. An H.264 or HEVC show's sections are kept there too ([`crate::hd::sections`]), each by the keys
//! of what its frames show ([`section_name`]).

use std::ops::Range;
use std::path::Path;

use super::{Canvas, Plan, Recipe, SlideInput, Transition};
use crate::TranscodeError;

/// The version of the pieces' drawing and of how their keys are made: a new one when either changes (2: M6.1302 Encore's
/// pans and zooms at 29.97 and their way, and its bands; 3: M6.1313 the order of the fields in the key, an NTSC SD
/// Blu-ray's bottom one first, and an SD Blu-ray's MPEG-2 drawn field by field; 4: M6.1338 whether the fields are mixed
/// in the key, a DVD's drawn field by field and mixed; 5: M6.1347 Encore's Cube Spin; 6: M6.1351 a DVD's drawn whole
/// again, each frame at one moment, and the mixing out of the key; 7: M6.1359 a narrow border's band whole pixels across
/// an upright edge; 8: M6.1366 a Wipe's band across a level or upright edge on a DVD in Encore's steps; 9: M6.1372 those
/// bands also on a Blu-ray and with Anti-Aliasing, none before the Wipe starts, a narrow one at 16:9 as wide as a wide
/// one's).
const PIECES_VERSION: &str = "pieces-9";

/// One piece of a show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlidePiece {
    /// Its key in the cache ([`piece_name`]).
    pub key: u64,
    /// Its frames in the show.
    pub frames: Range<u64>,
    /// The slides whose tiles it counts for: a moving slide's own, the two slides of a transition (Encore's line over a
    /// tile stands for the slide's pan and zoom and the transitions into and out of it).
    pub tiles: Range<usize>,
}

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PieceOf {
    /// The transition at the cut into this slide.
    Cut(usize),
    /// This moving slide's own frames.
    Moving(usize),
}

impl PieceOf {
    /// The slides whose tiles it counts for ([`SlidePiece::tiles`]).
    fn tiles(self) -> Range<usize> {
        match self {
            Self::Cut(slide) => slide.saturating_sub(1)..slide.saturating_add(1),
            Self::Moving(slide) => slide..slide.saturating_add(1),
        }
    }
}

impl Plan<'_> {
    /// Whether slide `slide` pans or zooms.
    fn moves(&self, slide: usize) -> bool {
        self.slides
            .get(slide)
            .and_then(|slide| slide.motion)
            .is_some_and(super::Motion::moves)
    }

    /// Slide `slide`'s frames in the show as [`Plan::recipe`] lays them out: those of the transition into it, its own,
    /// those of the transition out of it.
    fn laid_out(&self, slide: usize) -> [Range<u64>; 3] {
        let start = self.starts.get(slide).copied().unwrap_or(0);
        let frames = self.show.length(slide);
        let into = match slide {
            0 => 0,
            _ => self.show.cut(slide).after.min(frames),
        };
        let out = if slide.saturating_add(1) < self.slides.len() {
            let out = self.show.cut(slide.saturating_add(1)).before;
            out.min(frames.saturating_sub(into))
        } else {
            0
        };
        let (own, end) = (start.saturating_add(into), start.saturating_add(frames));
        let out = end.saturating_sub(out);
        [start..own, own..out, out..end]
    }

    /// The pieces of the show and their frames, in order, worked out slide by slide (a slide may be long).
    pub(super) fn pieces(&self) -> Vec<(PieceOf, Range<u64>)> {
        let mut pieces: Vec<(PieceOf, Range<u64>)> = Vec::new();
        let mut add = |piece: PieceOf, frames: Range<u64>| {
            if frames.is_empty() {
                return;
            }
            match pieces.last_mut() {
                Some((last, before)) if *last == piece && before.end == frames.start => {
                    before.end = frames.end;
                }
                _ => pieces.push((piece, frames)),
            }
        };
        for slide in 0..self.slides.len().min(self.starts.len()) {
            let [into, own, out] = self.laid_out(slide);
            add(PieceOf::Cut(slide), into);
            if self.moves(slide) {
                add(PieceOf::Moving(slide), own);
            }
            add(PieceOf::Cut(slide.saturating_add(1)), out);
        }
        pieces
    }

    /// The key of piece `piece` of `frames`, its slides' pictures known by `stamps` ([`picture_stamp`]).
    fn piece_key(&self, (piece, frames): (PieceOf, Range<u64>), stamps: &[u64]) -> u64 {
        let canvas = self.canvas;
        let mut key = Fnv::new();
        key.add(PIECES_VERSION);
        key.add(&format!(
            "{}x{} {}:{} {}/{} {} {}",
            canvas.width,
            canvas.height,
            canvas.target.num,
            canvas.target.den,
            canvas.fps.0,
            canvas.fps.1,
            canvas.fields,
            canvas.bottom_first
        ));
        key.add(&frames.end.saturating_sub(frames.start).to_string());
        match piece {
            // A moving slide's own frames, one after another from the first one's moment ([`Show::moment_of_lead`]).
            PieceOf::Moving(slide) => {
                key.add("own");
                let start = self.starts.get(slide).copied().unwrap_or(0);
                let lead = self
                    .show
                    .cut(slide)
                    .before
                    .saturating_add(frames.start.saturating_sub(start));
                self.add_slide(&mut key, slide, lead, stamps);
            }
            // A transition's frames (no more than its length), each with its moments.
            PieceOf::Cut(_) => {
                for frame in frames {
                    match self.recipe(frame) {
                        Some(Recipe::Cut {
                            cut,
                            from,
                            to,
                            at,
                            frames,
                        }) => {
                            let transition = self.cuts.get(cut).copied().unwrap_or(self.transition);
                            key.add(&format!(
                                "cut {:?} {:?} {at}/{frames}",
                                transition.kind, transition.options
                            ));
                            self.add_slide(&mut key, cut.saturating_sub(1), from, stamps);
                            self.add_slide(&mut key, cut, to, stamps);
                        }
                        Some(Recipe::Own { slide, lead }) => {
                            key.add("own");
                            self.add_slide(&mut key, slide, lead, stamps);
                        }
                        None => key.add("none"),
                    }
                }
            }
        }
        key.finish()
    }

    /// Adds to `key` slide `slide`'s picture (by its stamp, how it is fitted and its alpha) and, when it moves, its motion
    /// and where it is in it `lead` frames from the first frame that shows it (of the frames that show it: what its moments
    /// are made of, [`super::Show::moment_of_lead`]).
    fn add_slide(&self, key: &mut Fnv, slide: usize, lead: u64, stamps: &[u64]) {
        let Some(input) = self.slides.get(slide) else {
            key.add("no slide");
            return;
        };
        key.add(&format!(
            "slide {:016x} {:?} {}",
            stamps.get(slide).copied().unwrap_or(0),
            input.fit,
            input.opaque
        ));
        if let Some(motion) = input.motion.filter(|motion| motion.moves()) {
            key.add(&format!("{motion:?} {lead}/{}", self.show.shown(slide)));
        }
    }
}

/// What a show's pieces are drawn on.
#[derive(Debug, Clone, Copy)]
pub enum PieceCanvas<'a> {
    /// A DVD's frame (and an SD Blu-ray's of MPEG-2).
    Disc {
        /// The standard.
        standard: disccraft_mpeg2venc::Standard,
        /// Shown 16:9.
        wide: bool,
        /// M6.1313: two fields, drawn field by field (an SD Blu-ray's); if not, a DVD's, drawn whole, each frame at one
        /// moment (M6.1351).
        fields: bool,
    },
    /// A Blu-ray's frame encoded by [`crate::slideshow::render_slideshow_hd`] with these options.
    Hd(&'a crate::hd::HdOptions),
}

impl PieceCanvas<'_> {
    /// The canvas of the frames.
    pub(super) fn canvas(self) -> Canvas {
        match self {
            Self::Disc {
                standard,
                wide,
                fields,
            } => super::disc_canvas(standard, wide, fields),
            Self::Hd(options) => super::hd_canvas(options),
        }
    }
}

/// M6.1300: the pieces of the show of `slides` (and the show's `transition`) on `canvas`, in order. Each slide's file is
/// looked at for its stamp ([`picture_stamp`]); none is opened.
///
/// # Errors
///
/// When the slides' lengths are out of range or a slide's file cannot be looked at.
pub fn slideshow_pieces(
    slides: &[SlideInput],
    transition: Transition,
    canvas: PieceCanvas<'_>,
) -> Result<Vec<SlidePiece>, TranscodeError> {
    ShowParts::of(slides, transition, canvas).map(|parts| parts.pieces)
}

/// M6.1300: the names of the files a build's cache keeps of the show of `slides` (and the show's `transition`) on
/// `canvas` once it is rendered: the markers of its pieces ([`piece_name`]), and an H.264 or HEVC show's sections
/// ([`section_name`]). A build names them so that its cache keeps them (M6.630), also when it takes the show as it is.
///
/// # Errors
///
/// As [`slideshow_pieces`].
pub fn show_part_names(
    slides: &[SlideInput],
    transition: Transition,
    canvas: PieceCanvas<'_>,
) -> Result<Vec<String>, TranscodeError> {
    let parts = ShowParts::of(slides, transition, canvas)?;
    let pieces = parts.pieces.iter().map(|piece| piece_name(piece.key));
    let sections = parts.sections.iter().map(|(_, key)| section_name(*key));
    Ok(pieces.chain(sections).collect())
}

/// The version of the sections' form and of how their keys are made: a new one when either changes (2: M6.1302 an SD
/// Blu-ray's still slides in the middle 704 of its frame, which its key does not hold; 3: M6.1313 an SD Blu-ray's H.264
/// says the format's pixel shapes, an NTSC one's bottom field first).
const SECTIONS_VERSION: &str = "sections-3";

/// M6.1300: a show's pieces, and the sections of an H.264 or HEVC show with their keys.
pub(super) struct ShowParts {
    pub(super) pieces: Vec<SlidePiece>,
    /// Each section's frames (the encoder started again on the first, [`crate::hd::restart_frames`]) and its key: the
    /// encoder's settings and what each of its frames shows (a frame of a piece by the piece's key, a still slide's by
    /// its picture). None for an MPEG-2 one, whose encoder goes through the whole show.
    pub(super) sections: Vec<(Range<u64>, u64)>,
}

impl ShowParts {
    pub(super) fn of(
        slides: &[SlideInput],
        transition: Transition,
        canvas: PieceCanvas<'_>,
    ) -> Result<Self, TranscodeError> {
        let drawn_on = canvas.canvas();
        let (frame_counts, total, _) = super::validate_slides(slides, drawn_on.fps)?;
        let plan = Plan::new(slides, &frame_counts, transition, drawn_on);
        let stamps = slides
            .iter()
            .map(|slide| picture_stamp(&slide.image))
            .collect::<Result<Vec<u64>, TranscodeError>>()?;
        let pieces: Vec<SlidePiece> = plan
            .pieces()
            .into_iter()
            .map(|(piece, frames)| SlidePiece {
                key: plan.piece_key((piece, frames.clone()), &stamps),
                frames,
                tiles: piece.tiles(),
            })
            .collect();
        let sections = match canvas {
            PieceCanvas::Hd(options) if options.codec != crate::hd::HdCodec::Mpeg2 => {
                let starts = super::slide_starts(&frame_counts);
                let restarts = crate::hd::restart_frames(&starts);
                let firsts = std::iter::once(0).chain(
                    restarts
                        .iter()
                        .filter_map(|start| u64::try_from(*start).ok()),
                );
                let ends = restarts
                    .iter()
                    .filter_map(|start| u64::try_from(*start).ok())
                    .chain(std::iter::once(total));
                firsts
                    .zip(ends)
                    .map(|(first, end)| {
                        let key = section_key(&plan, (first..end, &pieces), &stamps, options);
                        (first..end, key)
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        Ok(Self { pieces, sections })
    }

    /// Leaves the marker of each piece in the cache `kept` gives the files of: the show has been rendered (every frame
    /// of each piece drawn with its key, now or into a section kept). One that cannot be written is only a line not
    /// green.
    pub(super) fn mark_drawn(&self, kept: &super::ShowCache<'_>) {
        for piece in &self.pieces {
            let _ = std::fs::write((kept.file)(&piece_name(piece.key)), b"drawn");
        }
    }
}

/// The key of the section of `frames` of `plan` (whose pieces are `pieces`, in order) encoded with `options`: what its
/// frames show, run by run (a piece's from a frame of it on, a still slide's own picture).
fn section_key(
    plan: &Plan<'_>,
    (frames, pieces): (Range<u64>, &[SlidePiece]),
    stamps: &[u64],
    options: &crate::hd::HdOptions,
) -> u64 {
    let mut key = Fnv::new();
    key.add(SECTIONS_VERSION);
    key.add(&format!("{options:?}"));
    key.add(&frames.end.saturating_sub(frames.start).to_string());
    let mut frame = frames.start;
    while frame < frames.end {
        let next = pieces.partition_point(|piece| piece.frames.end <= frame);
        let piece = pieces.get(next);
        let end = match piece {
            Some(piece) if piece.frames.contains(&frame) => {
                let end = piece.frames.end.min(frames.end);
                key.add(&format!(
                    "piece {:016x} {} {}",
                    piece.key,
                    frame.saturating_sub(piece.frames.start),
                    end.saturating_sub(frame)
                ));
                end
            }
            _ => {
                let before = piece.map_or(frames.end, |piece| piece.frames.start);
                match plan.recipe(frame) {
                    Some(Recipe::Own { slide, .. }) => {
                        let start = plan.starts.get(slide).copied().unwrap_or(0);
                        let own_end = start.saturating_add(plan.show.length(slide));
                        let end = before
                            .min(own_end)
                            .min(frames.end)
                            .max(frame.saturating_add(1));
                        let input = plan.slides.get(slide);
                        key.add(&format!(
                            "still {:016x} {:?} {:?} {}",
                            stamps.get(slide).copied().unwrap_or(0),
                            input.map(|input| input.fit),
                            input.map(|input| input.opaque),
                            end.saturating_sub(frame)
                        ));
                        end
                    }
                    _ => {
                        key.add("none");
                        frame.saturating_add(1)
                    }
                }
            }
        };
        frame = end;
    }
    key.finish()
}

/// The name of the marker that the piece of key `key` is rendered.
#[must_use]
pub fn piece_name(key: u64) -> String {
    format!("piece-{key:016x}.drawn")
}

/// The name of the file the section of key `key` is kept in.
#[must_use]
pub fn section_name(key: u64) -> String {
    format!("section-{key:016x}.h264s")
}

/// What tells the picture file at `path` from another: where it is, its size and time, and how its colours and pixels
/// are read (its own colours, a pixel shape the project chose). M6.1430: 0 for the black after a show's last slide, which
/// has no file ([`SlideInput::black`]).
///
/// # Errors
///
/// When the file cannot be looked at.
pub fn picture_stamp(path: &Path) -> Result<u64, TranscodeError> {
    if path.as_os_str().is_empty() {
        return Ok(0);
    }
    let metadata = crate::document_metadata(path).map_err(|error| crate::io_error(path, error))?;
    let time = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default();
    let place = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut stamp = Fnv::new();
    stamp.add(&place.to_string_lossy());
    stamp.add(&format!(
        "{} {} {} {} {:?}",
        metadata.len(),
        time.as_secs(),
        time.subsec_nanos(),
        crate::has_own_colours(path),
        crate::chosen_pixel_aspect(path)
    ));
    // M6.1513: a picture of PQ that says it is brighter than 1,000 cd/m² had its highlights white.
    if crate::is_bright_still(path) {
        stamp.add("bright");
    }
    Ok(stamp.finish())
}

/// FNV-1a, 64 bits.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Adds `text`, and a separator after it.
    fn add(&mut self, text: &str) {
        for byte in text.bytes().chain([0]) {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::error::Error;

    use super::{PieceCanvas, SlidePiece, show_part_names, slideshow_pieces};
    use crate::slideshow::{Motion, SlideFit, SlideInput, SlideTransition, Transition};

    fn transition(kind: SlideTransition) -> Transition {
        Transition {
            kind,
            seconds: 1.0,
            options: crate::transitions::Options::FIRST,
        }
    }

    const WEST_TO_EAST: Motion = Motion {
        from: (-1, 0),
        to: (1, 0),
        zoom: 0,
    };

    /// The tiles of `after` that a build whose cache holds the pieces of `before` shows not rendered: those of a piece
    /// whose key is not among them.
    fn red(before: &[SlidePiece], after: &[SlidePiece]) -> BTreeSet<usize> {
        let drawn: BTreeSet<u64> = before.iter().map(|piece| piece.key).collect();
        after
            .iter()
            .filter(|piece| !drawn.contains(&piece.key))
            .flat_map(|piece| piece.tiles.clone())
            .collect()
    }

    /// M6.1300: a show's pieces change as Encore's lines go red (docs/encore-behavior.md 9.10, a show of seven slides as
    /// the one measured there): a slide's transition its two tiles, a transition made None no tile (the next slide's
    /// line stays green), a slide's pan and zoom its tile and those joined to it by a transition (also when its length
    /// changes), a still slide's length none, the show's transition made Slide from None the slides it gives one.
    #[test]
    fn a_change_turns_red_the_tiles_encore_does() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("transcode-slide-pieces")?;
        let mut slides = Vec::new();
        for slide in 0..7_u8 {
            let path = dir.path().join(format!("{slide}.png"));
            let level = slide.saturating_mul(30);
            std::fs::write(
                &path,
                disccraft_test_support::pictures::stored_png(64, 48, [level, 255 - level, 90]),
            )?;
            slides.push(SlideInput {
                image: path,
                seconds: 4.0,
                fit: SlideFit::ScaleAndMatte,
                transition: None,
                motion: None,
                opaque: false,
                held: false,
            });
        }
        // Slide 2 moves between two transitions, slide 3 has its own, slide 4 moves with a cut after it, slide 5 moves
        // between two cuts.
        let none = Some(Transition::NONE);
        let set = |slides: &mut Vec<SlideInput>, slide: usize, change: &dyn Fn(&mut SlideInput)| {
            if let Some(slide) = slides.get_mut(slide) {
                change(slide);
            }
        };
        set(&mut slides, 2, &|slide| slide.motion = Some(WEST_TO_EAST));
        set(&mut slides, 3, &|slide| {
            slide.transition = Some(transition(SlideTransition::Wipe));
        });
        set(&mut slides, 4, &|slide| {
            slide.motion = Some(WEST_TO_EAST);
            slide.transition = none;
        });
        set(&mut slides, 5, &|slide| {
            slide.motion = Some(WEST_TO_EAST);
            slide.transition = none;
        });
        let canvas = PieceCanvas::Disc {
            standard: disccraft_mpeg2venc::Standard::Pal,
            wide: false,
            fields: false,
        };
        let show = transition(SlideTransition::CrossDissolve);
        let before = slideshow_pieces(&slides, show, canvas)?;
        // A piece for each of the four transitions and each of the three moving slides.
        assert_eq!(before.len(), 7, "{before:?}");
        assert_eq!(
            red(&before, &slideshow_pieces(&slides, show, canvas)?),
            BTreeSet::new()
        );
        let changed = |change: &dyn Fn(&mut Vec<SlideInput>), show: Transition| {
            let mut edited = slides.clone();
            change(&mut edited);
            slideshow_pieces(&edited, show, canvas).map(|after| red(&before, &after))
        };
        let tiles = |tiles: &[usize]| tiles.iter().copied().collect::<BTreeSet<usize>>();
        // A slide's transition: the slide and the next.
        for (slide, expected) in [(1, [1, 2]), (3, [3, 4])] {
            let edited = changed(
                &|slides| {
                    set(slides, slide, &|slide| {
                        slide.transition = Some(transition(SlideTransition::DipToBlack));
                    });
                },
                show,
            )?;
            assert_eq!(edited, tiles(&expected), "slide {slide}'s transition");
        }
        // Made None: no tile (the next one's line stays green; the slide's own is gone).
        let edited = changed(
            &|slides| set(slides, 0, &|slide| slide.transition = none),
            show,
        )?;
        assert_eq!(edited, tiles(&[]), "slide 0's transition made None");
        // A slide's pan and zoom: the tiles joined to it by a transition, also when its length changes.
        let pan = |slide: usize| {
            move |slides: &mut Vec<SlideInput>| {
                set(slides, slide, &|slide| {
                    slide.motion = Some(Motion {
                        from: (0, -1),
                        to: (0, 1),
                        zoom: 1,
                    });
                });
            }
        };
        for (slide, expected) in [(2, &[1, 2, 3][..]), (4, &[3, 4]), (5, &[5])] {
            assert_eq!(
                changed(&pan(slide), show)?,
                tiles(expected),
                "slide {slide}'s pan and zoom"
            );
        }
        let edited = changed(&|slides| set(slides, 4, &|slide| slide.seconds = 6.0), show)?;
        assert_eq!(edited, tiles(&[3, 4]), "moving slide 4's length");
        // A still slide's length: none.
        for slide in [1, 3, 6] {
            let edited = changed(
                &|slides| set(slides, slide, &|slide| slide.seconds = 7.0),
                show,
            )?;
            assert_eq!(edited, tiles(&[]), "still slide {slide}'s length");
        }
        // The show's transition from None to Slide: the slides it gives a transition (0 to 3: into 1, 2 and 3), not 4,
        // whose transitions in and out are its own.
        let cut_show = Transition::NONE;
        let before = slideshow_pieces(&slides, cut_show, canvas)?;
        let after = slideshow_pieces(&slides, transition(SlideTransition::Slide), canvas)?;
        assert_eq!(red(&before, &after), tiles(&[0, 1, 2, 3]));
        Ok(())
    }

    /// M6.1300: the pieces worked out slide by slide are those of the show's frames one by one ([`Plan::recipe`]): with
    /// cuts, transitions longer than their slides, a held slide, slides of a frame.
    #[test]
    fn the_pieces_are_those_of_the_frames() -> Result<(), Box<dyn Error>> {
        use super::PieceOf;
        use crate::slideshow::{Canvas, Plan, Recipe, SIXTEEN_NINE};
        let dir = disccraft_test_support::TempDir::new("transcode-slide-pieces-frames")?;
        let path = dir.path().join("slide.png");
        std::fs::write(
            &path,
            disccraft_test_support::pictures::stored_png(32, 18, [9, 99, 199]),
        )?;
        let canvas = Canvas {
            width: 32,
            height: 18,
            target: SIXTEEN_NINE,
            fps: (10, 1),
            beside: true,
            fields: false,
            bottom_first: false,
        };
        let show = transition(SlideTransition::CrossDissolve);
        // Each show: each slide's frames, whether it moves and is held, and its own transition.
        let shows: [&[(u64, bool, bool, Option<Transition>)]; 4] = [
            &[
                (7, false, false, None),
                (10, true, false, Some(Transition::NONE)),
                (8, false, false, None),
                (10, true, false, None),
                (9, false, false, None),
            ],
            &[
                (1, true, false, None),
                (1, true, false, None),
                (3, true, false, None),
                (20, true, false, None),
                (2, true, false, None),
            ],
            &[
                (12, true, false, None),
                (4, false, true, None),
                (12, true, false, None),
            ],
            &[(30, true, true, None)],
        ];
        for (index, layout) in shows.iter().enumerate() {
            let slides: Vec<SlideInput> = layout
                .iter()
                .map(|(_, moving, held, transition)| SlideInput {
                    image: path.clone(),
                    seconds: 1.0,
                    fit: SlideFit::ScaleAndMatte,
                    transition: *transition,
                    motion: moving.then_some(WEST_TO_EAST),
                    opaque: false,
                    held: *held,
                })
                .collect();
            let counts: Vec<u64> = layout.iter().map(|(frames, ..)| *frames).collect();
            let plan = Plan::new(&slides, &counts, show, canvas);
            let mut expected: Vec<(PieceOf, std::ops::Range<u64>)> = Vec::new();
            for frame in 0..counts.iter().sum::<u64>() {
                let piece = match plan.recipe(frame) {
                    Some(Recipe::Cut { cut, .. }) => Some(PieceOf::Cut(cut)),
                    Some(Recipe::Own { slide, .. }) => layout
                        .get(slide)
                        .filter(|slide| slide.1)
                        .map(|_| PieceOf::Moving(slide)),
                    None => None,
                };
                match (piece, expected.last_mut()) {
                    (Some(piece), Some((last, frames)))
                        if *last == piece && frames.end == frame =>
                    {
                        frames.end = frame + 1;
                    }
                    (Some(piece), _) => expected.push((piece, frame..frame + 1)),
                    (None, _) => {}
                }
            }
            assert_eq!(plan.pieces(), expected, "show {index}");
        }
        Ok(())
    }

    /// M6.1300: an H.264 Blu-ray show's sections are named with its pieces' markers; an MPEG-2 one has none.
    #[test]
    fn an_h264_show_names_its_sections() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("transcode-slide-sections")?;
        let mut slides = Vec::new();
        for slide in 0..3_u8 {
            let path = dir.path().join(format!("{slide}.png"));
            std::fs::write(
                &path,
                disccraft_test_support::pictures::stored_png(
                    64,
                    48,
                    [slide.saturating_mul(80), 40, 90],
                ),
            )?;
            slides.push(SlideInput {
                image: path,
                seconds: 2.0,
                fit: SlideFit::ScaleAndMatte,
                transition: None,
                motion: (slide == 1).then_some(WEST_TO_EAST),
                opaque: false,
                held: false,
            });
        }
        let show = transition(SlideTransition::CrossDissolve);
        let mut options = crate::hd::HdOptions {
            width: 1280,
            height: 720,
            fps_num: 24_000,
            fps_den: 1001,
            target_kbps: 8_000,
            max_kbps: 12_000,
            codec: crate::hd::HdCodec::H264,
            quality: 5,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::default(),
            interlaced: false,
            wide: true,
            preset: Default::default(),
        };
        let names = show_part_names(&slides, show, PieceCanvas::Hd(&options))?;
        let count = |prefix: &str| names.iter().filter(|name| name.starts_with(prefix)).count();
        // Two transitions and the moving slide; a section for each slide.
        assert_eq!((count("piece-"), count("section-")), (3, 3), "{names:?}");
        options.codec = crate::hd::HdCodec::Mpeg2;
        let names = show_part_names(&slides, show, PieceCanvas::Hd(&options))?;
        assert_eq!(
            names
                .iter()
                .filter(|name| name.starts_with("section-"))
                .count(),
            0
        );
        Ok(())
    }

    /// Files in `dir` whose names start with `prefix`.
    fn named(dir: &std::path::Path, prefix: &str) -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(prefix))
            .collect()
    }

    /// M6.1300: an H.264 show rendered section by section into a cache is the stream rendered whole, to the byte, and
    /// rendered again takes every section as it is. A change to one slide's transition encodes again the two sections it
    /// shows in, no other, and the stream is again the one rendered whole. Each piece leaves its marker.
    #[test]
    fn sections_join_into_the_whole_stream() -> Result<(), Box<dyn Error>> {
        use crate::slideshow::{ShowCache, render_slideshow_hd};
        let dir = disccraft_test_support::TempDir::new("transcode-slide-sections-join")?;
        let cache = dir.path().join("cache");
        std::fs::create_dir_all(&cache)?;
        // Pictures with detail, slide 1 panning, a cross dissolve of 10 frames at each cut.
        let mut slides = Vec::new();
        for slide in 0..4_u32 {
            let path = dir.path().join(format!("{slide}.png"));
            let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
            let mut encoder = png::Encoder::new(file, 160, 90);
            encoder.set_color(png::ColorType::Rgb);
            let picture: Vec<u8> = (0..90_u32)
                .flat_map(|y| (0..160_u32).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let at = x.wrapping_mul(7) ^ y.wrapping_mul(13) ^ slide.wrapping_mul(71);
                    [at, at.wrapping_mul(3), at.wrapping_mul(5)].map(|level| (level & 0xff) as u8)
                })
                .collect();
            encoder.write_header()?.write_image_data(&picture)?;
            slides.push(SlideInput {
                image: path,
                seconds: 1.0,
                fit: SlideFit::ScaleAndMatte,
                transition: None,
                motion: (slide == 1).then_some(WEST_TO_EAST),
                opaque: false,
                held: false,
            });
        }
        let show = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.4,
            options: crate::transitions::Options::FIRST,
        };
        let options = crate::hd::HdOptions {
            width: 320,
            height: 180,
            fps_num: 25,
            fps_den: 1,
            target_kbps: 1_000,
            max_kbps: 2_000,
            codec: crate::hd::HdCodec::H264,
            quality: crate::BEST_QUALITY,
            rendering: crate::Rendering::default(),
            mode: crate::RateMode::Vbr,
            interlaced: false,
            wide: true,
            preset: Default::default(),
        };
        let file = |name: &str| cache.join(name);
        let kept = ShowCache { file: &file };
        let mut run = 0_u32;
        let mut rendered = |slides: &[SlideInput], kept: Option<&ShowCache<'_>>| {
            run = run.saturating_add(1);
            let (es, index) = (
                dir.path().join(format!("{run}.h264")),
                dir.path().join(format!("{run}.idx")),
            );
            let mut reports = 0_u32;
            render_slideshow_hd(slides, show, (&es, &index), &options, kept, &mut |_| {
                reports = reports.saturating_add(1);
            })?;
            Ok::<_, Box<dyn Error>>((std::fs::read(es)?, std::fs::read(index)?, reports))
        };
        let (whole, whole_index, _) = rendered(&slides, None)?;
        assert!(named(&cache, "").is_empty(), "nothing kept without a cache");
        let (joined, joined_index, _) = rendered(&slides, Some(&kept))?;
        assert!(
            joined == whole && joined_index == whole_index,
            "the joined sections are the whole stream"
        );
        let sections = named(&cache, "section-");
        // Four sections (one for each slide); three transitions and the moving slide marked drawn.
        assert_eq!((sections.len(), named(&cache, "piece-").len()), (4, 4));
        // Again: every section taken as it is, nothing encoded (only the end reported).
        let (again, again_index, reports) = rendered(&slides, Some(&kept))?;
        assert!(again == whole && again_index == whole_index);
        assert_eq!((reports, named(&cache, "section-")), (1, sections.clone()));

        // Slide 2's transition: the sections of slides 2 and 3.
        let mut edited = slides.clone();
        if let Some(slide) = edited.get_mut(2) {
            slide.transition = Some(Transition {
                kind: SlideTransition::DipToBlack,
                ..show
            });
        }
        let (whole, whole_index, _) = rendered(&edited, None)?;
        let (joined, joined_index, _) = rendered(&edited, Some(&kept))?;
        assert!(
            joined == whole && joined_index == whole_index,
            "the edited show's joined sections are its whole stream"
        );
        assert_eq!(named(&cache, "section-").difference(&sections).count(), 2);
        assert_eq!(
            named(&cache, "piece-").len(),
            5,
            "the new transition's marker beside the old"
        );
        Ok(())
    }
}
