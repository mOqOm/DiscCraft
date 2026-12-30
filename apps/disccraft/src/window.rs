//! DiscCraft's window, and the one that takes its place when the graphics device it is drawn with is lost (M6.1355,
//! `disccraft_ui_egui::graphics`).
//!
//! eframe makes a window's device once and cannot replace it. So a lost one ends that run of eframe ([`Held`] closes the
//! window without the questions of a close and gives DiscCraft back), and [`run`] starts another with the same
//! `egui::Context` and the same DiscCraft, where the window was. A graphics card that does not come back leaves the window
//! to the processor, and when there is no window at all, the system's own box says so: the unsaved work has a copy by
//! then, and what runs goes on to its end.

use crate::{AppWrapper, Launch};
use disccraft_ui_egui::XorLines;
use disccraft_ui_egui::graphics::{
    DrawnBy, Graphics, KeptPictures, Next, Renewals, WindowPlace, ask_without_window,
};
use eframe::egui;
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the jobs are looked at while there is no window, and a window that cannot be given up yet.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// What goes from one window to the next.
struct Kept {
    /// DiscCraft, while no window has it.
    app: Option<AppWrapper>,
    /// The first window's context, which every later one is given.
    ctx: Option<egui::Context>,
    place: WindowPlace,
}

/// DiscCraft in one window.
struct Held {
    app: Option<AppWrapper>,
    kept: Rc<RefCell<Kept>>,
    graphics: Graphics,
    place: WindowPlace,
    trial: Rc<RefCell<Trial>>,
    /// DiscCraft was told that the device is lost.
    told: bool,
    /// This window ends for another to take its place.
    leaving: bool,
    /// When the next pass is to look again: said in the pass itself, for egui forgets what is asked for before one.
    again: Option<Duration>,
    /// Hides the window as it ends, and has eframe notice its end.
    away: Box<dyn Fn()>,
}

impl Held {
    /// Whether the window can be given up for another now: it is seen (a minimized one waits until it is), nothing is being
    /// dragged in it (the button's release would never come), and no dialog of the system's stands over it.
    fn may_leave(&self, ctx: &egui::Context, input: &egui::RawInput) -> bool {
        input.viewport().visible() != Some(false)
            && !ctx.input(|before| before.pointer.any_down())
            && self
                .app
                .as_ref()
                .and_then(|wrapper| wrapper.app.as_ref())
                .is_none_or(disccraft_ui_egui::DiscCraftApp::may_change_window)
    }

    /// Before each pass: a lost device ends this window.
    fn look_at_the_device(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        self.again = self.trial.borrow_mut().step(&self.graphics);
        if self.leaving || !self.graphics.is_lost() {
            return;
        }
        if !std::mem::replace(&mut self.told, true)
            && let Some(app) = self.app.as_mut().and_then(|wrapper| wrapper.app.as_mut())
        {
            app.graphics_lost(ctx, &self.graphics);
        }
        if !self.may_leave(ctx, input) {
            self.again = Some(LOOK_AGAIN);
            return;
        }
        self.leaving = true;
        // eframe ends a window whose close was asked for and not taken back.
        if let Some(window) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            window.events.push(egui::ViewportEvent::Close);
        }
    }
}

impl eframe::App for Held {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(wait) = self.again.take() {
            ctx.request_repaint_after(wait);
        }
        // (Not in the last pass: DiscCraft would ask about unsaved work, and it is not closed.)
        if !self.leaving
            && let Some(app) = self.app.as_mut()
        {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if !self.leaving {
            self.place.note(frame);
            self.graphics.drawn(ui.ctx());
        }
        if let Some(app) = self.app.as_mut() {
            app.ui(ui, frame);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.look_at_the_device(ctx, raw_input);
        if let Some(app) = self.app.as_mut() {
            app.raw_input_hook(ctx, raw_input);
        }
    }
}

/// The window ends: with DiscCraft, or without it.
impl Drop for Held {
    fn drop(&mut self) {
        if !self.leaving {
            return;
        }
        (self.away)();
        let mut kept = self.kept.borrow_mut();
        kept.place = self.place;
        kept.app = self.app.take();
    }
}

/// Hides `cc`'s window and moves it by a pixel. A window on a lost Vulkan device is only hidden by egui-wgpu, never closed
/// (wgpu would end the program), so its end is no event; and eframe sees that a run is over at the next event of a window,
/// which the move is.
fn away(cc: &eframe::CreationContext<'_>) -> Box<dyn Fn()> {
    let Some(window) = cc.winit_window().map(Arc::downgrade) else {
        return Box::new(|| {});
    };
    Box::new(move || {
        let Some(window) = window.upgrade() else {
            return;
        };
        window.set_visible(false);
        if let Ok(mut position) = window.outer_position() {
            position.x = position.x.saturating_add(1);
            window.set_outer_position(position);
        }
    })
}

/// A loss of the graphics device made to happen, to try what follows it (docs/testing.md): `DISCCRAFT_LOSE_GRAPHICS`, the
/// seconds after the start at which it is lost (`5` or `5,20`), and `DISCCRAFT_REFUSE_GRAPHICS`, how many of the windows
/// made after that cannot be. (And M6.1360, a crash so many seconds after the start: `DISCCRAFT_CRASH=panic@5`.)
struct Trial {
    started: Instant,
    crash: Option<(crate::Crash, Duration)>,
    /// When it is lost, the last first.
    lose: Vec<Duration>,
    refuse: usize,
}

impl Trial {
    fn from_environment() -> Self {
        let read = |name| std::env::var(name).unwrap_or_default();
        Self {
            crash: crate::crash_in_the_environment()
                .and_then(|(crash, after)| Some((crash, after?))),
            ..Self::parse(
                &read("DISCCRAFT_LOSE_GRAPHICS"),
                &read("DISCCRAFT_REFUSE_GRAPHICS"),
            )
        }
    }

    fn parse(lose: &str, refuse: &str) -> Self {
        let mut lose: Vec<Duration> = lose
            .split(',')
            .filter_map(|seconds| seconds.trim().parse().ok())
            .map(Duration::from_secs)
            .collect();
        lose.sort_by(|a, b| b.cmp(a));
        Self {
            started: Instant::now(),
            crash: None,
            lose,
            refuse: refuse.trim().parse().unwrap_or(0),
        }
    }

    /// Crashes, or loses the device of `graphics`, when it is time to; gives how long that is away.
    fn step(&mut self, graphics: &Graphics) -> Option<Duration> {
        let until = |at: Duration| at.saturating_sub(self.started.elapsed());
        let crash = self.crash.map(|(_, at)| until(at));
        if let (Some((crash, _)), Some(Duration::ZERO)) = (self.crash, crash) {
            crash.happen();
        }
        let lose = self.lose.last().copied().map(until);
        if lose == Some(Duration::ZERO) {
            let _ = self.lose.pop();
            graphics.lose();
            return None;
        }
        crash.into_iter().chain(lose).min()
    }

    /// Whether the window about to be made is not to be.
    fn refuses(&mut self) -> bool {
        let refuses = self.refuse > 0;
        self.refuse = self.refuse.saturating_sub(1);
        refuses
    }
}

/// DiscCraft from its first window to its end.
pub(crate) fn run(launch: Launch) -> ExitCode {
    let kept = Rc::new(RefCell::new(Kept {
        app: None,
        ctx: None,
        place: WindowPlace::at_start(),
    }));
    let trial = Rc::new(RefCell::new(Trial::from_environment()));
    let mut renewals = Renewals::default();
    let mut drawn_by = DrawnBy::Usual;
    let mut launch = Some(launch);
    loop {
        let (place, ctx) = {
            let kept = kept.borrow();
            (kept.place, kept.ctx.clone())
        };
        let made_by = if ctx.is_some() && trial.borrow_mut().refuses() {
            DrawnBy::Nothing
        } else {
            drawn_by
        };
        // (The first window is made at once, as it always was.)
        let made = if ctx.is_some() {
            while_tried_is_kept(&kept);
            Graphics::try_out(made_by)
        } else {
            Ok(())
        }
        .and_then(|()| {
            while_tried_is_kept(&kept);
            one_window(
                (&kept, &trial),
                ctx,
                (place, made_by),
                launch.take().unwrap_or_default(),
            )
            .map_err(|error| error.to_string())
        });
        let next = match (made, kept.borrow().app.is_some()) {
            // DiscCraft was closed.
            (Ok(()), false) => return ExitCode::SUCCESS,
            (Err(error), false) => {
                use std::io::Write;
                // A closed error stream is not a reason to panic.
                let _ = writeln!(std::io::stderr(), "DiscCraft could not start: {error}");
                return ExitCode::FAILURE;
            }
            (Ok(()), true) => renewals.lost(Instant::now()),
            (Err(error), true) => {
                disccraft_ui_egui::graphics::log(&format!("No new window: {error}"));
                renewals.failed()
            }
        };
        match next {
            Next::Again { wait, software } => {
                drawn_by = if software {
                    DrawnBy::Software
                } else {
                    DrawnBy::Usual
                };
                let until = Instant::now() + wait;
                while Instant::now() < until {
                    let _ = go_on(&kept);
                    std::thread::sleep(LOOK_AGAIN);
                }
            }
            Next::GiveUp => {
                if !ask(&kept) {
                    return ExitCode::FAILURE;
                }
                renewals = Renewals::default();
                drawn_by = DrawnBy::Usual;
            }
        }
    }
}

/// One window at `place`, until it is closed, or lost (then `kept` has DiscCraft again): the first (no `ctx` yet) starts
/// DiscCraft with `launch`.
fn one_window(
    (kept, trial): (&Rc<RefCell<Kept>>, &Rc<RefCell<Trial>>),
    ctx: Option<egui::Context>,
    (place, drawn_by): (WindowPlace, DrawnBy),
    launch: Launch,
) -> eframe::Result {
    let graphics = Graphics::default();
    let options = options(place, graphics.configuration(drawn_by));
    // M6.1311: the lines of a dragged pick whip or link, blended with what is under them as Encore's XOR.
    let xor_lines = XorLines::for_options(&options);
    let (kept, trial) = (Rc::clone(kept), Rc::clone(trial));
    eframe::run_native_ext(
        "DiscCraft",
        options,
        ctx,
        Box::new(move |cc| {
            graphics.watch(cc);
            xor_lines.install(cc);
            let before = kept.borrow_mut().app.take();
            let app = match before {
                Some(mut wrapper) => {
                    place.put(cc);
                    let missing = KeptPictures::give_again(&cc.egui_ctx);
                    if let Some(app) = wrapper.app.as_mut() {
                        app.window_renewed(&cc.egui_ctx, drawn_by, missing);
                    }
                    wrapper
                }
                None => AppWrapper::new(cc, launch),
            };
            kept.borrow_mut().ctx = Some(cc.egui_ctx.clone());
            Ok(Box::new(Held {
                app: Some(app),
                kept,
                graphics,
                place,
                trial,
                told: false,
                leaving: false,
                again: None,
                away: away(cc),
            }))
        }),
    )
}

fn options(place: WindowPlace, wgpu_options: eframe::WgpuConfiguration) -> eframe::NativeOptions {
    // Like Encore, start maximized; the panels take their share of the screen.
    let viewport = place.build(
        egui::ViewportBuilder::default()
            .with_title("DiscCraft")
            .with_inner_size([1280.0, 800.0])
            // Files dragged in from Explorer are imported into the project (as in Encore).
            .with_drag_and_drop(true)
            // The application icon (assets/app-icon) on the window and the taskbar, and the ID the Linux desktop
            // file names (Wayland app ID, X11 window class).
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../../../assets/app-icon/hicolor/256x256/apps/io.github.mOqOm.DiscCraft.png"
                ))
                .unwrap_or_default(),
            )
            .with_app_id("io.github.mOqOm.DiscCraft"),
    );
    eframe::NativeOptions {
        viewport,
        wgpu_options,
        ..Default::default()
    }
}

/// M6.1637: while the device of the last trial is kept ([`Graphics::tried_gone`], some seconds after it was made), the jobs
/// go on and no new device is made.
fn while_tried_is_kept(kept: &RefCell<Kept>) {
    while !Graphics::tried_gone() {
        let _ = go_on(kept);
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// While there is no window: DiscCraft's jobs go on (the disc of a finished build is written). Gives whether one runs.
fn go_on(kept: &RefCell<Kept>) -> bool {
    let mut kept = kept.borrow_mut();
    let Kept { app, ctx, .. } = &mut *kept;
    match (app.as_mut().and_then(|wrapper| wrapper.app.as_mut()), ctx) {
        (Some(app), Some(ctx)) => app.go_on_without_window(ctx),
        _ => false,
    }
}

/// No window can be made: says so in the system's own box while the jobs go on, and gives whether to try again. When not,
/// waits for the jobs to end.
fn ask(kept: &RefCell<Kept>) -> bool {
    let question = {
        let mut kept = kept.borrow_mut();
        let app = kept.app.as_mut().and_then(|wrapper| wrapper.app.as_mut());
        let Some(app) = app else {
            return false;
        };
        app.no_window()
    };
    let answer = std::thread::spawn(move || ask_without_window(&question));
    while !answer.is_finished() {
        let _ = go_on(kept);
        std::thread::sleep(LOOK_AGAIN);
    }
    if answer.join().unwrap_or(false) {
        return true;
    }
    while go_on(kept) {
        std::thread::sleep(LOOK_AGAIN);
    }
    let app = kept.borrow_mut().app.take();
    if let Some(mut app) = app.and_then(|mut wrapper| wrapper.app.take()) {
        app.close_without_window();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Graphics, Trial};
    use std::time::Duration;

    #[test]
    fn a_trial_loses_the_device_at_its_times() {
        let trial = Trial::parse("20, 5,x", "2");
        assert_eq!(
            trial.lose,
            [Duration::from_secs(20), Duration::from_secs(5)]
        );
        let mut refuses = trial;
        assert!(refuses.refuses() && refuses.refuses() && !refuses.refuses());
        let mut none = Trial::parse("", "");
        assert!(none.lose.is_empty() && !none.refuses());

        // The time is told until it has come, and then the device is lost, once.
        let graphics = Graphics::default();
        let mut trial = Trial::parse("0,1000", "");
        assert_eq!(trial.step(&graphics), None);
        assert!(graphics.is_lost());
        let left = trial.step(&graphics);
        assert!(left.is_some_and(|left| left > Duration::from_secs(900)));
    }
}
