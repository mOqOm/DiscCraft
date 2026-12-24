//! M6.1424: a show's frames one at a time and in any order, for the Monitor, which plays a slideshow as Encore's does: drawn
//! by the same plan and the same drawing as the disc's ([`Plan`]), so that the slide, its pan and zoom and the transition
//! at a time are the ones the build puts there.
//!
//! Each frame is one moment, as a DVD's is: where a Blu-ray's frame is two fields, the Monitor shows the first one's
//! moment for the whole frame (a paused frame of two moments would show a comb, which no television shows).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use disccraft_mpeg2venc::Standard;

use super::{
    Canvas, OpenSlide, Plan, SlideInput, Transition, disc_canvas, unsupported, validate_slides,
};
use crate::TranscodeError;
use crate::picture::SIXTEEN_NINE;

/// The disc's frames a show is seen on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewedOn {
    /// The disc's TV standard.
    pub standard: Standard,
    /// Whether an SD show is 16:9.
    pub wide: bool,
    /// The HD frame of a Blu-ray's show: width, height, and frames a second as a fraction.
    pub hd: Option<(u32, u32, u32, u32)>,
}

impl ViewedOn {
    fn canvas(self) -> Canvas {
        let canvas = disc_canvas(self.standard, self.wide, false);
        let canvas = match self.hd {
            Some((width, height, num, den)) => Canvas {
                width,
                height,
                target: SIXTEEN_NINE,
                fps: (u64::from(num), u64::from(den.max(1))),
                ..canvas
            },
            None => canvas,
        };
        // Drawn on the threads of what is shown in the window ([`crate::front`]), not on the builds'.
        Canvas {
            beside: false,
            ..canvas
        }
    }

    /// The part of the frame its pictures fill, which a television shows: its first column and how many (the middle of a
    /// DVD's 720 pixels, the whole HD frame).
    fn seen(self) -> (u32, u32) {
        if let Some((width, ..)) = self.hd {
            return (0, width);
        }
        let active = match self.standard {
            Standard::Ntsc => crate::picture::ACTIVE_WIDTH,
            Standard::Pal => crate::picture::PAL_ACTIVE_WIDTH,
        };
        (super::OUTPUT_WIDTH.saturating_sub(active) / 2, active)
    }
}

/// Where a slide is in its show, in seconds, on the show's frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlidePlace {
    /// Its first frame: its chapter.
    pub start: f64,
    /// The first frame that shows it alone, after the transition into it.
    pub alone: f64,
    /// Where it ends: the next one's first frame, or the show's end or the black before that.
    pub end: f64,
}

/// A show as the Monitor plays it: its slides laid out on the disc's frames. Nothing of its pictures is read to make one.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewedShow {
    slides: Vec<SlideInput>,
    frame_counts: Vec<u64>,
    frames: u64,
    transition: Transition,
    on: ViewedOn,
}

impl ViewedShow {
    /// The show of `slides`, with `transition` between those that have none of their own, on the frames `on`.
    ///
    /// # Errors
    ///
    /// When there is no slide, or their lengths are out of range.
    pub fn new(
        slides: Vec<SlideInput>,
        transition: Transition,
        on: ViewedOn,
    ) -> Result<Self, TranscodeError> {
        let canvas = on.canvas();
        if canvas.width == 0 || canvas.height == 0 || canvas.fps.0 == 0 {
            return Err(unsupported("no frame to show the slides on"));
        }
        let (frame_counts, frames, _) = validate_slides(&slides, canvas.fps)?;
        Ok(Self {
            slides,
            frame_counts,
            frames,
            transition,
            on,
        })
    }

    /// Its frames a second.
    #[must_use]
    pub fn fps(&self) -> f64 {
        let (num, den) = self.on.canvas().fps;
        // `as` is exact for a frame rate.
        num as f64 / den.max(1) as f64
    }

    /// How long it plays, in seconds.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.fps()
    }

    /// Where each slide is (the black after the last one is none: [`SlideInput::black`]).
    #[must_use]
    pub fn places(&self) -> Vec<SlidePlace> {
        let plan = self.plan();
        let fps = self.fps();
        plan.starts
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.slides.get(*index).is_some_and(SlideInput::is_black))
            .map(|(index, start)| SlidePlace {
                start: *start as f64 / fps,
                alone: start.saturating_add(plan.show.cut(index).after) as f64 / fps,
                end: start.saturating_add(plan.show.length(index)) as f64 / fps,
            })
            .collect()
    }

    /// The slide whose own still picture frame `number` is; `None` for one of a moving slide or a transition.
    #[must_use]
    pub fn shows_still(&self, number: u64) -> Option<usize> {
        let super::Recipe::Own { slide, .. } = self.plan().recipe(number)? else {
            return None;
        };
        let moves = self
            .slides
            .get(slide)?
            .motion
            .is_some_and(super::Motion::moves);
        (!moves).then_some(slide)
    }

    fn plan(&self) -> Plan<'_> {
        Plan::new(
            &self.slides,
            &self.frame_counts,
            self.transition,
            self.on.canvas(),
        )
    }
}

/// A slide opened for a show, or why it could not be.
type Opened = Result<OpenSlide, String>;

/// Draws the frames of a [`ViewedShow`], with the slides around the last one drawn kept open.
pub struct ShowPictures {
    show: Arc<ViewedShow>,
    opened: BTreeMap<usize, Opened>,
    /// The slide being opened before it is shown, on a thread of its own.
    opening: Option<(usize, JoinHandle<Opened>)>,
}

impl std::fmt::Debug for ShowPictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShowPictures").finish_non_exhaustive()
    }
}

impl ShowPictures {
    /// Ready to draw `show`.
    #[must_use]
    pub fn new(show: Arc<ViewedShow>) -> Self {
        Self {
            show,
            opened: BTreeMap::new(),
            opening: None,
        }
    }

    /// The show they are of.
    #[must_use]
    pub fn show(&self) -> &Arc<ViewedShow> {
        &self.show
    }

    /// Frame `number` of the show (its last one past the end) as a television shows it, at `size` pixels (RGB), and the
    /// index of the slide when it is a still slide's own picture: the same picture for each of its frames.
    ///
    /// # Errors
    ///
    /// When a slide it is drawn from cannot be read.
    pub fn frame(
        &mut self,
        number: u64,
        size: (u32, u32),
    ) -> Result<(Vec<u8>, Option<usize>), TranscodeError> {
        let show = Arc::clone(&self.show);
        let plan = show.plan();
        let recipe = plan
            .recipe(number.min(show.frames.saturating_sub(1)))
            .ok_or_else(|| unsupported("no such frame in the slideshow"))?;
        let (first, last) = recipe.slides();
        // (The one after is kept: it may have been opened ahead.)
        self.opened
            .retain(|index, _| (first..=last.saturating_add(1)).contains(index));
        for index in first..=last {
            self.open(index);
        }
        for index in first..=last {
            if let Some(Err(message)) = self.opened.get(&index) {
                return Err(TranscodeError::Unsupported(message.clone()));
            }
        }
        let find = |index: usize| {
            self.opened
                .get(&index)
                .and_then(|slide| slide.as_ref().ok())
        };
        let (picture, still) = plan.draw(recipe, &find)?;
        let canvas = plan.canvas;
        let seen = seen_at(
            &picture,
            (canvas.width, canvas.height),
            show.on.seen(),
            size,
        )
        .ok_or_else(|| unsupported("the frame cannot be shown at that size"))?;
        Ok((seen, still))
    }

    /// Begins to open the slide after the one frame `number` shows, on a thread of its own, unless it is open: a large
    /// photo takes longer to read than a frame lasts.
    pub fn open_ahead(&mut self, number: u64) {
        let show = Arc::clone(&self.show);
        let Some(recipe) = show.plan().recipe(number) else {
            return;
        };
        let next = recipe.slides().1.saturating_add(1);
        let begun = self
            .opening
            .as_ref()
            .is_some_and(|(index, _)| *index == next);
        if begun || self.opened.contains_key(&next) {
            return;
        }
        let Some(slide) = show.slides.get(next).cloned() else {
            return;
        };
        let canvas = show.on.canvas();
        self.opening = std::thread::Builder::new()
            .name("disccraft-next-slide".to_string())
            .spawn(move || open_slide(&slide, canvas))
            .ok()
            .map(|opening| (next, opening));
    }

    /// Has slide `index` in `opened`.
    fn open(&mut self, index: usize) {
        if self.opened.contains_key(&index) {
            return;
        }
        let ahead = self.opening.take_if(|(at, _)| *at == index);
        let opened = match ahead {
            Some((_, opening)) => opening
                .join()
                .unwrap_or_else(|_| Err("a slide crashed".to_string())),
            None => self.show.slides.get(index).map_or_else(
                || Err("no such slide".to_string()),
                |slide| open_slide(slide, self.show.on.canvas()),
            ),
        };
        let _ = self.opened.insert(index, opened);
    }
}

/// `slide` ready to be drawn on `canvas`. A picture of many pixels waits for its turn, as in a build.
fn open_slide(slide: &SlideInput, canvas: Canvas) -> Opened {
    let _turn = disccraft_photo::Turn::to_read(&slide.image);
    OpenSlide::new(slide, canvas).map_err(|error| error.to_string())
}

/// The columns `(left, across)` of the frame `rgb` of `width` x `height` pixels, stretched over `size` pixels: each one
/// mixed of the four nearest. `None` when the sizes do not fit the frame.
fn seen_at(
    rgb: &[u8],
    (width, height): (u32, u32),
    (left, across): (u32, u32),
    size: (u32, u32),
) -> Option<Vec<u8>> {
    if (left, across) == (0, width) && size == (width, height) {
        return Some(rgb.to_vec());
    }
    let columns = steps(left, across, size.0)?;
    let rows = steps(0, height, size.1)?;
    let stride = usize::try_from(width).ok()?.checked_mul(3)?;
    let mut out = Vec::with_capacity(columns.len().checked_mul(rows.len())?.checked_mul(3)?);
    for (row, below, down) in rows {
        let line = |row: usize| rgb.get(row.checked_mul(stride)?..)?.get(..stride);
        let (upper, lower) = (line(row)?, line(below)?);
        for (column, after, right) in &columns {
            let (a, b) = (column.checked_mul(3)?, after.checked_mul(3)?);
            for channel in 0..3 {
                let at = |line: &[u8], start: usize| {
                    line.get(start.saturating_add(channel))
                        .map(|v| u32::from(*v))
                };
                let across = |line: &[u8]| {
                    Some(
                        at(line, a)?.saturating_mul(256 - right)
                            + at(line, b)?.saturating_mul(*right),
                    )
                };
                let mixed =
                    across(upper)?.saturating_mul(256 - down) + across(lower)?.saturating_mul(down);
                out.push(u8::try_from(mixed.saturating_add(1 << 15) >> 16).unwrap_or(u8::MAX));
            }
        }
    }
    Some(out)
}

/// For each of `count` pixels over the `length` source pixels from `first`: the two it lies between and how far it is to
/// the second, of 256.
fn steps(first: u32, length: u32, count: u32) -> Option<Vec<(usize, usize, u32)>> {
    if length == 0 || count == 0 {
        return None;
    }
    let last = length - 1;
    let step = f64::from(length) / f64::from(count);
    (0..count)
        .map(|index| {
            let at = ((f64::from(index) + 0.5) * step - 0.5).clamp(0.0, f64::from(last));
            // `as` saturates; within the frame.
            let whole = at as u32;
            let part = ((at - f64::from(whole)) * 256.0) as u32;
            let place = |index: u32| usize::try_from(first.checked_add(index)?).ok();
            Some((
                place(whole)?,
                place(whole.saturating_add(1).min(last))?,
                part.min(256),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::super::{Motion, SlideFit, SlideInput, SlideTransition, Transition, for_each_frame};
    use super::{ShowPictures, ViewedOn, ViewedShow, seen_at};
    use disccraft_mpeg2venc::Standard;

    fn slide(dir: &Path, name: &str, seed: u32, motion: Option<Motion>) -> SlideInput {
        let path: PathBuf = dir.join(name);
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 160, 120);
        encoder.set_color(png::ColorType::Rgb);
        let picture: Vec<u8> = (0..160 * 120 * 3_u32)
            .map(|at| {
                u8::try_from((at / 3 % 160 * seed + at / 480 * 2 + at % 3 * 40) % 256).unwrap()
            })
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&picture).unwrap();
        SlideInput {
            image: path,
            seconds: 1.0,
            fit: SlideFit::ScaleAndMatte,
            transition: None,
            motion,
            opaque: false,
            held: false,
        }
    }

    /// M6.1424: any frame asked for alone, in any order, is the picture the build draws there: a still slide, one with pan
    /// and zoom, and the transitions between them, on a DVD's and on a Blu-ray's frame.
    #[test]
    fn each_frame_is_the_builds() {
        let dir = disccraft_test_support::TempDir::new("viewed-show").unwrap();
        let motion = Motion {
            from: (-1, 0),
            to: (1, 0),
            zoom: 1,
        };
        let slides = vec![
            slide(dir.path(), "a.png", 1, None),
            slide(dir.path(), "b.png", 2, Some(motion)),
            slide(dir.path(), "c.png", 3, None),
        ];
        let dissolve = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.4,
            options: crate::transitions::Options::FIRST,
        };
        for on in [
            ViewedOn {
                standard: Standard::Ntsc,
                wide: true,
                hd: None,
            },
            ViewedOn {
                standard: Standard::Ntsc,
                wide: true,
                hd: Some((1280, 720, 24_000, 1001)),
            },
        ] {
            let show = Arc::new(ViewedShow::new(slides.clone(), dissolve, on).unwrap());
            let canvas = on.canvas();
            let mut built = Vec::new();
            for_each_frame(
                &slides,
                &show.frame_counts,
                dissolve,
                canvas,
                0..show.frames,
                &mut |frame, _| {
                    built.push(frame.to_vec());
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(built.len() as u64, show.frames);
            let mut pictures = ShowPictures::new(Arc::clone(&show));
            let size = (canvas.width, canvas.height);
            let last = show.frames - 1;
            for number in [0, last, 28, 30, 35, 22, 45, 60, 1] {
                pictures.open_ahead(number);
                let (seen, _) = pictures.frame(number, size).unwrap();
                let whole = &built[usize::try_from(number).unwrap()];
                let want = seen_at(whole, size, on.seen(), size).unwrap();
                assert!(seen == want, "frame {number} on {on:?}");
            }
            // Past the end: the last one.
            let end = pictures.frame(last + 100, size).unwrap().0;
            assert!(end == pictures.frame(last, size).unwrap().0);
            // The still slides' own frames say which one they are, and only those.
            assert_eq!(show.shows_still(1), Some(0));
            assert_eq!(show.shows_still(36), None);
            assert_eq!(show.shows_still(last), Some(2));
            assert_eq!(show.shows_still(last + 1), None);
            let places = show.places();
            assert_eq!(places.len(), 3);
            assert!(places[0].alone == 0.0 && places[1].alone > places[1].start);
        }
    }

    /// M6.1430: the black after the last slide: cut to without a transition, drawn as black, no slide of its own, and the
    /// slides before it as they are without it.
    #[test]
    fn a_show_goes_on_in_black() {
        let dir = disccraft_test_support::TempDir::new("viewed-show-black").unwrap();
        let motion = Motion {
            from: (-1, 0),
            to: (1, 0),
            zoom: 1,
        };
        let slides = vec![
            slide(dir.path(), "a.png", 1, None),
            slide(dir.path(), "b.png", 2, Some(motion)),
        ];
        let dissolve = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.4,
            options: crate::transitions::Options::FIRST,
        };
        let on = ViewedOn {
            standard: Standard::Pal,
            wide: false,
            hd: None,
        };
        let without = Arc::new(ViewedShow::new(slides.clone(), dissolve, on).unwrap());
        let black = [slides, vec![SlideInput::black(2.0)]].concat();
        let with = Arc::new(ViewedShow::new(black, dissolve, on).unwrap());
        assert_eq!((without.frames, with.frames), (50, 100));
        assert_eq!(with.places(), without.places());
        assert_eq!(with.places()[1].end, 2.0);
        let mut pictures = [&without, &with].map(|show| ShowPictures::new(Arc::clone(show)));
        for number in [0, 24, 26, 40, 49] {
            let [one, other] = pictures
                .each_mut()
                .map(|show| show.frame(number, (720, 576)).unwrap().0);
            assert!(one == other, "frame {number}");
            assert!(one.iter().any(|value| *value > 0));
        }
        for number in [50, 99] {
            let seen = pictures[1].frame(number, (720, 576)).unwrap().0;
            assert!(seen.iter().all(|value| *value == 0), "frame {number}");
        }
    }

    /// M6.1424: a slide whose file is gone is an error, not a crash, and the slides beside it are still shown.
    #[test]
    fn a_missing_slide_is_told() {
        let dir = disccraft_test_support::TempDir::new("viewed-show-missing").unwrap();
        let mut slides = vec![
            slide(dir.path(), "a.png", 1, None),
            slide(dir.path(), "b.png", 2, None),
        ];
        slides[1].image = dir.path().join("gone.png");
        let cut = Transition {
            kind: SlideTransition::CrossDissolve,
            seconds: 0.0,
            options: crate::transitions::Options::FIRST,
        };
        let on = ViewedOn {
            standard: Standard::Pal,
            wide: false,
            hd: None,
        };
        let show = Arc::new(ViewedShow::new(slides, cut, on).unwrap());
        let mut pictures = ShowPictures::new(show);
        assert!(pictures.frame(0, (64, 48)).is_ok());
        pictures.open_ahead(0);
        assert!(pictures.frame(30, (64, 48)).is_err());
        assert_eq!(pictures.frame(0, (64, 48)).unwrap().0.len(), 64 * 48 * 3);
        assert!(pictures.frame(0, (0, 48)).is_err());
        assert!(ViewedShow::new(Vec::new(), cut, on).is_err());
    }
}
