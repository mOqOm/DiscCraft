//! M6.1290: whether each slideshow is rendered into the build's cache, for the line over the tiles of its slides in the
//! Slideshow viewer (Encore draws a red line over the thumbnail of a slide with a transition out of it or Pan & Zoom until
//! File ▸ Render ▸ Slideshows, a green one after: docs/encore-behavior.md 9.10). M6.1300: each tile on its own, by the
//! pieces it stands for (its pan and zoom, the transitions into and out of it), so that a change turns red only the tiles
//! whose pieces it changes, as Encore's.
//!
//! Working it out reads every slide's file and probes the project's media for the rates the build gives the shows
//! (`slideshow.renderStatus`, by the keys the build finds them by), so it is worked out on a snapshot of the project on a
//! thread of its own, once what can change it has stopped for a moment: an edit, a render, a build, another place for the
//! build (what has the transcode status asked for again). Until the answer comes the tiles keep the colour they had; a
//! show not answered for yet has no line.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use disccraft_project::Project;
use serde_json::Value;

use crate::app::DiscCraftApp;

/// How long what can change the answer must have stopped before the shows are looked at again.
const SETTLE: Duration = Duration::from_millis(500);

/// An answer: each show and whether each of its slides' tiles is rendered (`None`: it could not be worked out).
type Answer = Option<BTreeMap<u64, Vec<bool>>>;

/// What the tiles know of the shows' rendering, and the question being worked out.
#[derive(Default)]
pub(crate) struct RenderLines {
    /// The last answer: each show and whether each of its slides' tiles is rendered.
    known: BTreeMap<u64, Vec<bool>>,
    /// What to ask with (`slideshow.renderStatus`'s parameters), and since when it is due, while it is.
    due: Option<(Instant, Value)>,
    /// The answer being worked out.
    job: Option<mpsc::Receiver<Answer>>,
}

impl RenderLines {
    /// Whether the tile of slide `slide` of slideshow `show` is rendered, as last worked out; `None` before the first
    /// answer for it.
    pub(crate) fn rendered(&self, show: u64, slide: usize) -> Option<bool> {
        self.known.get(&show)?.get(slide).copied()
    }

    /// Something that can change the answer happened: the shows are asked about again with `params` (as
    /// `asset.transcodeStatus` is asked: the build's output and place), once such things have stopped for [`SETTLE`].
    pub(crate) fn ask_again(&mut self, params: Value) {
        self.due = Some((Instant::now(), params));
    }

    /// Takes the answer when it has come (`block`: waits for it). One that could not be worked out leaves what was known.
    fn take_answer(&mut self, block: bool) {
        let Some(job) = &self.job else {
            return;
        };
        let answer = if block {
            job.recv().ok().flatten()
        } else {
            match job.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => None,
            }
        };
        self.job = None;
        if let Some(known) = answer {
            self.known = known;
        }
    }
}

#[cfg(test)]
impl RenderLines {
    /// Takes `tiles` for `show`'s slides as an answer would say them.
    pub(crate) fn know(&mut self, show: u64, tiles: Vec<bool>) {
        let _ = self.known.insert(show, tiles);
    }
}

/// Whether a slide of `project` has the line over its tile ([`crate::slideshow_view::has_render_line`]).
fn any_line(project: &Project) -> bool {
    project.slideshows.values().any(|show| {
        (0..show.slides.len()).any(|index| {
            crate::slideshow_view::has_render_line(&show.slides, index, show.transition)
        })
    })
}

/// Starts working out the answer for `project` (saved at `path`) on a thread of its own; the window is drawn again when
/// it is ready.
fn start(
    project: Project,
    path: Option<PathBuf>,
    params: Value,
    ctx: &egui::Context,
) -> mpsc::Receiver<Answer> {
    let (send, answer) = mpsc::channel();
    let ctx = ctx.clone();
    // No thread: the sender is dropped, and the answer is one that could not be worked out.
    let _ = std::thread::Builder::new()
        .name("disccraft-render-lines".to_owned())
        .spawn(move || {
            let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut session = disccraft_engine::Session::new();
                session.project = project;
                session.path = path;
                session
                    .execute("slideshow.renderStatus", &params)
                    .ok()
                    .map(|value| parse(&value))
            }));
            let _ = send.send(worked.ok().flatten());
            ctx.request_repaint();
        });
    answer
}

/// The shows of `slideshow.renderStatus`'s answer, and whether each of their slides' tiles is rendered.
fn parse(value: &Value) -> BTreeMap<u64, Vec<bool>> {
    let shows = value.get("slideshows").and_then(Value::as_array);
    shows
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let show = entry.get("slideshow").and_then(Value::as_u64)?;
            let slides = entry.get("slides").and_then(Value::as_array)?;
            let tiles = slides.iter().map(|tile| tile.as_bool().unwrap_or(false));
            Some((show, tiles.collect()))
        })
        .collect()
}

impl DiscCraftApp {
    /// Every pass: takes the answer when it has come, and starts working one out when one is due and what can change it
    /// has stopped for [`SETTLE`] (at once, waiting for it, in the headless test window: [`Self::wait_refresh`]). Nothing
    /// is asked while no slide has the line.
    pub(crate) fn poll_render_lines(&mut self, ctx: &egui::Context) {
        let lines = &mut self.render_lines;
        lines.take_answer(false);
        if lines.job.is_some() {
            return;
        }
        let Some((since, _)) = &lines.due else {
            return;
        };
        if !any_line(&self.session.project) {
            lines.due = None;
            return;
        }
        let left = SETTLE.saturating_sub(since.elapsed());
        if !self.wait_refresh && !left.is_zero() {
            ctx.request_repaint_after(left);
            return;
        }
        let Some((_, params)) = lines.due.take() else {
            return;
        };
        lines.job = Some(start(
            self.session.project.clone(),
            self.session.path.clone(),
            params,
            ctx,
        ));
        if self.wait_refresh {
            self.render_lines.take_answer(true);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use serde_json::json;

    #[test]
    fn an_answer_is_read_and_a_broken_one_keeps_what_was_known() {
        let mut lines = RenderLines::default();
        assert_eq!(lines.rendered(1, 0), None);
        let answer = json!({ "slideshows": [
            { "slideshow": 1, "rendered": true, "slides": [true, false] },
            { "slideshow": 2, "rendered": false, "slides": [false] },
        ] });
        let (send, job) = mpsc::channel();
        send.send(Some(parse(&answer))).unwrap();
        lines.job = Some(job);
        lines.take_answer(false);
        let known = |lines: &RenderLines| {
            [(1, 0), (1, 1), (1, 2), (2, 0)].map(|(show, slide)| lines.rendered(show, slide))
        };
        assert_eq!(known(&lines), [Some(true), Some(false), None, Some(false)]);
        // One that could not be worked out (the thread stopped) leaves the colours as they were.
        let (send, job) = mpsc::channel::<Answer>();
        drop(send);
        lines.job = Some(job);
        lines.take_answer(false);
        assert!(lines.job.is_none());
        assert_eq!(known(&lines), [Some(true), Some(false), None, Some(false)]);
    }

    /// While edits keep coming, nothing is asked: the shows are looked at once they stop for a moment.
    #[test]
    fn the_shows_are_looked_at_once_the_edits_stop() {
        let mut window = crate::ui_test::Window::new();
        window.app.wait_refresh = false;
        let ctx = egui::Context::default();
        let show = window.run("slideshow.create", json!({}))["slideshow"]
            .as_u64()
            .unwrap();
        let project = &mut window.app.session.project;
        let picture = project
            .add_asset(std::path::Path::new("slide.png"))
            .unwrap();
        project
            .add_slide(show, picture, disccraft_project::Tick(254_016_000_000))
            .unwrap();
        project.slideshow_mut(show).unwrap().slides[0].effect =
            Some(disccraft_project::SlideEffect::default());
        let lines = |window: &crate::ui_test::Window| {
            let lines = &window.app.render_lines;
            (lines.due.is_some(), lines.job.is_some())
        };
        window.app.render_lines.ask_again(json!({}));
        window.app.poll_render_lines(&ctx);
        assert_eq!(
            lines(&window),
            (true, false),
            "not while edits may still come"
        );
        // Settled: it is asked (no build place: nothing is rendered).
        let settled = Instant::now().checked_sub(SETTLE).unwrap();
        window.app.render_lines.due = Some((settled, json!({})));
        window.app.poll_render_lines(&ctx);
        assert_eq!(lines(&window), (false, true));
        window.app.render_lines.take_answer(true);
        assert_eq!(window.app.render_lines.rendered(show, 0), Some(false));
        assert_eq!(lines(&window), (false, false));
    }
}
