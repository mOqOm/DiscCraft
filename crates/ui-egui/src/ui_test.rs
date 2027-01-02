//! M6.618: DiscCraft's whole window driven by a test: drawn headless, its painted texts read, a text found and
//! clicked, file dialogs answered by the test. For the paths the UI sweep ([`crate::sweep_tests`]) seldom reaches,
//! tested one by one.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use craft_dialogs::{Answer, Request};
use std::path::PathBuf;

use crate::DiscCraftApp;
use crate::sandbox::Sandbox;

/// The window's size (points).
const SCREEN: egui::Vec2 = egui::vec2(1600.0, 1000.0);

/// M6.1528: does `attempt`, a playback, until it goes as wanted (`Ok`). One that did not (`Err`: what came instead) fails the
/// test, unless the playback itself says that it fell behind (`true`: a clip not ready in time, or left behind): then the
/// computer was too busy for it, and it is played again.
#[track_caller]
pub(crate) fn unless_behind(mut attempt: impl FnMut() -> Result<(), (String, bool)>) {
    let started = std::time::Instant::now();
    while let Err((found, behind)) = attempt() {
        assert!(behind, "in time: {found}");
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "never in time: {found}"
        );
        eprintln!("played again (it fell behind): {found}");
    }
}

/// M6.1576: where each of the program's other threads is, after `why`, as a crash record has its places: `cargo xtask symbolicate
/// <the test's output> target/debug/deps` writes the function and the line under each. For a test that has waited much longer
/// than it should for something: a thread that waits for a lock, for another thread, or for a file, and where. This one (the
/// test's) is among them: a thread of its own asks.
pub(crate) fn threads_now(why: &str) -> String {
    #[cfg(windows)]
    {
        use std::fmt::Write as _;
        let program = std::env::current_exe().unwrap_or_default();
        let program = program.file_name().unwrap_or_default().to_string_lossy();
        let symbols = disccraft_platform::crash::symbols_id().unwrap_or("unknown");
        let mut text =
            format!("=== threads: {why}\nbuild: a test, symbols {symbols} ({program})\n");
        let asks = std::thread::Builder::new()
            .name("disccraft-asks-where".to_owned())
            .spawn(disccraft_platform::crash::other_threads);
        let threads = asks.ok().and_then(|asks| asks.join().ok());
        for thread in threads.unwrap_or_default() {
            let name = thread.name.as_deref().unwrap_or("(no name)");
            let _ = writeln!(text, "thread {} {name}:", thread.id);
            for place in &thread.places {
                let _ = writeln!(text, "  {place}");
            }
        }
        text
    }
    #[cfg(not(windows))]
    format!("=== threads: {why}\n(told on Windows only)\n")
}

/// M6.1764: what each window of a floated panel gets in its next pass ([`Window::own_windows`]).
pub(crate) type OwnEvents =
    std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<egui::ViewportId, Vec<egui::Event>>>>;

/// A window of DiscCraft with no project's welcome screen, in the sandbox (no program started, no disc written, no
/// sound played, no update asked for); file dialogs are cancelled unless [`Window::answer_dialogs`] says otherwise.
pub(crate) struct Window {
    pub(crate) ctx: egui::Context,
    pub(crate) app: DiscCraftApp,
    time: f64,
    /// The window's size (points), and the display's pixels per point.
    screen: (egui::Vec2, f32),
    /// Whether it has the focus ([`Window::focus`]).
    focused: bool,
    /// The texts and frames the last pass painted only a part of.
    pub(crate) cut: Vec<Cut>,
    /// What the last pass painted.
    pub(crate) shown: Vec<(String, egui::Rect)>,
    /// The pictures the last pass painted (a texture and where: the menu viewer's canvas is its menu's).
    pub(crate) images: Vec<(egui::TextureId, egui::Rect)>,
    /// M6.1489: where each of [`Self::images`] was clipped to (the menu viewer's canvas, to what the viewer shows).
    image_clips: Vec<egui::Rect>,
    /// What assistive technology was told of the last pass, with `ctx.enable_accesskit()` ([`Window::unnamed`]).
    nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
    /// M6.1445: the node assistive technology was told has the keyboard (a control inside a group has it, where egui's
    /// focus is the group's).
    pub(crate) told_focus: Option<egui::accesskit::NodeId>,
    /// The boxes the last pass drew in the line of the keyboard's mark (M6.1186, [`crate::accessible::mark_focus`]).
    pub(crate) focus_marks: Vec<egui::Rect>,
    /// M6.1445: the boxes the last pass drew, outlined or filled, and their colour: among them craft-ui's focus rings
    /// and the shade of a control with the keyboard.
    pub(crate) outlines: Vec<(egui::Rect, egui::Color32)>,
    /// Whether the UI runtime takes the window's keys before each pass, as the app has it do from eframe's
    /// `raw_input_hook` (`framework_input`): the keys of its window commands (Ctrl+F6 to the next panel).
    pub(crate) runtime_keys: bool,
    /// M6.1482: the menu bar's rows the UI runtime gave back as chosen (with [`Self::runtime_keys`]), in order.
    pub(crate) chosen_rows: Vec<crate::menu_model::MenuCommand>,
    /// The pictures a renderer would have ([`Window::keep_pictures`]).
    renderer: Option<crate::graphics::tests::Renderer>,
    /// M6.1667: how soon the last pass asked to be drawn again (`Duration::MAX`: not until something happens).
    pub(crate) drawn_again: std::time::Duration,
    _sandbox: Sandbox,
}

impl Window {
    pub(crate) fn new() -> Self {
        let sandbox = Sandbox::open();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = DiscCraftApp::new(&ctx);
        app.welcome.open = false;
        // M6.671: the estimate and the check of a pass are there when it is drawn, as they were on this thread.
        app.wait_refresh = true;
        // The standard workspace as it starts (the tests share a settings folder: another test's saved layout, the
        // Menu workspace for one, would hide the panels a test uses).
        app.workspace = crate::workspace::WorkspaceId::default();
        app.dock
            .reset(&crate::workspace::reset_layout(&app.workspace));
        app.dialogs
            .set_override(Some(Box::new(|_request: &Request| Answer::Cancelled)));
        Self {
            ctx,
            app,
            time: 0.0,
            screen: (SCREEN, 1.0),
            focused: true,
            cut: Vec::new(),
            shown: Vec::new(),
            images: Vec::new(),
            image_clips: Vec::new(),
            nodes: Vec::new(),
            focus_marks: Vec::new(),
            told_focus: None,
            outlines: Vec::new(),
            runtime_keys: false,
            chosen_rows: Vec::new(),
            renderer: None,
            drawn_again: std::time::Duration::MAX,
            _sandbox: sandbox,
        }
    }

    /// A window of `size` points at `scale` around an app made elsewhere (the sweep's, with something of everything).
    pub(crate) fn around(ctx: egui::Context, app: DiscCraftApp, screen: (egui::Vec2, f32)) -> Self {
        Self {
            ctx,
            app,
            screen,
            ..Self::new()
        }
    }

    /// M6.1355: the pictures of the window (which has had no pass yet) are kept for another renderer, as the app has it do, and
    /// each pass fails that paints with a picture the renderer was not given.
    pub(crate) fn keep_pictures(&mut self) {
        crate::graphics::KeptPictures::keep(&self.ctx);
        self.renderer = Some(crate::graphics::tests::Renderer::default());
    }

    /// The colour in the middle of `picture` as the renderer has it ([`Self::keep_pictures`]).
    pub(crate) fn middle_of(&self, picture: &egui::TextureHandle) -> [u8; 3] {
        self.renderer
            .as_ref()
            .and_then(|renderer| renderer.middle(picture.id()))
            .unwrap_or_else(|| panic!("the picture is not there"))
    }

    /// The window is drawn by a new renderer from now on, which has no picture yet (its graphics device was lost).
    pub(crate) fn new_renderer(&mut self, drawn_by: crate::graphics::DrawnBy) {
        self.renderer = Some(crate::graphics::tests::Renderer::default());
        let missing = crate::graphics::KeptPictures::give_again(&self.ctx);
        self.app.window_renewed(&self.ctx, drawn_by, missing);
    }

    /// The window has the focus from now on, or another app's.
    pub(crate) fn focus(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// File and message dialogs answered by `answer` from now on.
    pub(crate) fn answer_dialogs(&mut self, answer: impl Fn(&Request) -> Answer + 'static) {
        self.app.dialogs.set_override(Some(Box::new(answer)));
    }

    /// Runs an engine command as the app does, panicking with its error.
    pub(crate) fn run(&mut self, id: &str, params: serde_json::Value) -> serde_json::Value {
        self.app
            .run_command_for(id, params.clone())
            .unwrap_or_else(|error| panic!("{id} {params}: {error}"))
    }

    /// M6.1788: opens the media file at `path` on a thread of its own and waits until it is open (`LONGEST_WAIT` at the
    /// most): a window that does not wait for reads puts off an edit that opens a program or a transport stream not open
    /// yet (a timeline made of it, say) until it is, which [`Self::run`] does not wait for.
    pub(crate) fn open(path: &std::path::Path) {
        let started = std::time::Instant::now();
        while !disccraft_build::media_open(path) {
            disccraft_transcode::warm(path);
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{} not opened",
                path.display()
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// A timeline of a video whose file is not there (so of a length nobody knows), put into the project; its id.
    pub(crate) fn timeline_with_video(&mut self) -> u64 {
        let project = &mut self.app.session.project;
        let video = project.add_asset(std::path::Path::new("main.m2v")).unwrap();
        project.add_timeline(video, None).unwrap().0
    }

    /// One pass of the window with `events`; what it painted is in [`Self::shown`].
    pub(crate) fn pass(&mut self, events: Vec<egui::Event>) -> &[(String, egui::Rect)] {
        self.pass_with(|input| input.events = events)
    }

    /// One pass with files dragged over the window (not yet dropped).
    pub(crate) fn hover_files(&mut self, files: &[PathBuf]) -> &[(String, egui::Rect)] {
        let hovered = files
            .iter()
            .map(|path| egui::HoveredFile {
                path: Some(path.clone()),
                ..Default::default()
            })
            .collect();
        self.pass_with(|input| input.hovered_files = hovered)
    }

    /// One pass with `files` dropped on the window, then a few to settle.
    pub(crate) fn drop_files(&mut self, files: &[PathBuf]) -> &[(String, egui::Rect)] {
        let _ = self.drop_pass(files);
        self.settle()
    }

    /// M6.1723: the one pass with `files` dropped on the window.
    pub(crate) fn drop_pass(&mut self, files: &[PathBuf]) -> &[(String, egui::Rect)] {
        let dropped = files
            .iter()
            .map(|path| -> egui::DroppedFileHandle { std::sync::Arc::new(Dropped(path.clone())) })
            .collect();
        self.pass_with(|input| input.dropped_files = dropped)
    }

    /// One pass of the window with the input `change` sets.
    fn pass_with(&mut self, change: impl FnOnce(&mut egui::RawInput)) -> &[(String, egui::Rect)] {
        self.time += 0.25;
        let mut input = egui::RawInput {
            time: Some(self.time),
            focused: self.focused,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.screen.0)),
            ..Default::default()
        };
        if let Some(root) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            root.native_pixels_per_point = Some(self.screen.1);
        }
        change(&mut input);
        let app = &mut self.app;
        if self.runtime_keys {
            app.framework_input(&self.ctx);
            // The rows the bar takes from this pass's input, by the commands of the frame that laid them out.
            let chosen = app.fired_menu.iter();
            let chosen = chosen.filter_map(|command| app.menu_commands.get(command).cloned());
            self.chosen_rows.extend(chosen);
        }
        let mut output = self.ctx.run_ui(input, |ui| app.ui(ui));
        let root = output.viewport_output.get(&egui::ViewportId::ROOT);
        self.drawn_again = root.map_or(std::time::Duration::MAX, |root| root.repaint_delay);
        app.dialogs.show_pending(None::<&eframe::Frame>);
        if let Some(renderer) = &mut self.renderer {
            renderer.paint(&mut output);
        }
        output.textures_delta.clear();
        if let Some(update) = output.platform_output.accesskit_update.take() {
            self.nodes = update.nodes;
            self.told_focus = Some(update.focus);
        }
        self.cut.clear();
        for clipped in &output.shapes {
            cuts(
                &clipped.shape,
                egui::emath::TSTransform::IDENTITY,
                clipped.clip_rect,
                &mut self.cut,
            );
        }
        let mut shown = Vec::new();
        let mut pictures = Vec::new();
        let mut clips = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, clipped.clip_rect, &mut shown);
            let before = pictures.len();
            images(&clipped.shape, &mut pictures);
            clips.resize(clips.len() + pictures.len() - before, clipped.clip_rect);
        }
        self.shown = shown;
        self.images = pictures;
        self.image_clips = clips;
        self.focus_marks.clear();
        for clipped in &output.shapes {
            focus_marks(&clipped.shape, &mut self.focus_marks);
        }
        self.outlines.clear();
        for clipped in &output.shapes {
            outlines(&clipped.shape, &mut self.outlines);
        }
        &self.shown
    }

    /// One turn of the minimized window, as eframe gives it (no pass: only the app's `logic`); what it asked of the
    /// window.
    pub(crate) fn hidden_pass(&mut self) -> Vec<egui::ViewportCommand> {
        let mut input = egui::RawInput::default();
        let _ = input.viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                minimized: Some(true),
                occluded: Some(false),
                ..Default::default()
            },
        );
        let app = &mut self.app;
        let output = self.ctx.run_logic(&input, |ctx| app.while_hidden(ctx));
        output.viewport_commands.into_values().flatten().collect()
    }

    /// M6.1397: the window is `size` points large from the next pass on (as when it is dragged larger).
    pub(crate) fn resize(&mut self, size: egui::Vec2) {
        self.screen.0 = size;
    }

    /// A few passes with no input (what a gesture opened is laid out and drawn).
    pub(crate) fn settle(&mut self) -> &[(String, egui::Rect)] {
        for _ in 0..3 {
            let _ = self.pass(Vec::new());
        }
        &self.shown
    }

    /// M6.1325: passes until the Timeline Viewer has measured the length of timeline `id` (at most `LONGEST_WAIT`),
    /// then a few to settle: the viewer asks for it without waiting (`asset.probe` on a thread of its own), and until
    /// it is known each pass fits the view to the window again, taking back a zoom made meanwhile. Whether it is
    /// measured.
    pub(crate) fn settle_timeline(&mut self, id: u64) -> bool {
        let started = std::time::Instant::now();
        while !self.app.timeline_lengths.contains_key(&id)
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            let _ = self.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.settle();
        self.app.timeline_lengths.contains_key(&id)
    }

    /// Passes until the media files opened are read (their status line is over), at most `LONGEST_WAIT`. M6.1357: by what
    /// the engine says is still being opened (`asset.pending`), after a first pass whose drawing asks for the files it
    /// needs: it went by the window's own flag, which a pass sets only once it has seen a file being opened, so on a busy
    /// computer a file still being read could be taken for one read (a timeline a frame long).
    pub(crate) fn settle_media(&mut self) -> &[(String, egui::Rect)] {
        let reading = crate::i18n::tl!("Reading media…");
        let started = std::time::Instant::now();
        let _ = self.pass(Vec::new());
        while (self.app.media_pending || self.app.status == reading || self.media_opening())
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            let _ = self.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.settle()
    }

    /// M6.1591: passes until the Monitor has what it asked its loader for (its picture, or why there is none, which it
    /// writes on black), at most `LONGEST_WAIT`, then a few to settle. The loader makes it on a thread of its own: on a
    /// busy computer the three passes of [`Self::settle`] went by before it had, and the Monitor still showed what it
    /// had before.
    pub(crate) fn settle_monitor(&mut self) -> &[(String, egui::Rect)] {
        let started = std::time::Instant::now();
        let _ = self.pass(Vec::new());
        while (self.app.monitor_wanted.is_some() || self.app.monitor_loader.busy())
            && started.elapsed() < disccraft_test_support::LONGEST_WAIT
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let _ = self.pass(Vec::new());
        }
        self.settle()
    }

    /// M6.1357: whether the engine is still opening a media file of the project (its length, or its pictures).
    fn media_opening(&mut self) -> bool {
        let answer = self
            .app
            .session
            .execute("asset.pending", &serde_json::json!({}))
            .unwrap_or_default();
        ["pending", "opening"].iter().any(|list| {
            answer
                .get(*list)
                .and_then(serde_json::Value::as_array)
                .is_some_and(|ids| !ids.is_empty())
        })
    }

    /// What the last pass drew that takes clicks and does not say what it is, after `ctx.enable_accesskit()`.
    pub(crate) fn unnamed(&self) -> Vec<crate::sweep_tests::Unnamed> {
        crate::sweep_tests::unnamed_widgets(&self.ctx, &self.nodes, &self.shown)
    }

    /// M6.1186: the rows of the last pass whose list's keys do not go to them
    /// ([`crate::sweep_tests::rows_without_keys`]).
    pub(crate) fn unkeyed(&self) -> Vec<crate::sweep_tests::Unnamed> {
        crate::sweep_tests::rows_without_keys(&self.ctx, &self.nodes)
    }

    /// What assistive technology was told of the last pass, by the id of each, after `ctx.enable_accesskit()`.
    pub(crate) fn told(&self) -> &[(egui::accesskit::NodeId, egui::accesskit::Node)] {
        &self.nodes
    }

    /// The last pass's node named `name`: the only one (M6.1795), but for those that are disabled when there is another.
    pub(crate) fn told_as(&self, name: &str) -> Option<&egui::accesskit::Node> {
        self.only(name, |_| true).map(|(_, node)| node)
    }

    /// M6.1795: the last pass's node named `name` that is `wanted`, one that can be used before the disabled ones. Two of
    /// them fail the test: the nodes come in no order of their own (a hash map's, which another computer's fonts, or a
    /// busy one's moment, changes), and a test took the last, now one and now the other.
    fn only(
        &self,
        name: &str,
        wanted: impl Fn(&egui::accesskit::Node) -> bool,
    ) -> Option<&(egui::accesskit::NodeId, egui::accesskit::Node)> {
        let named = |disabled: bool| -> Vec<_> {
            let nodes = self.nodes.iter().filter(|(_, node)| {
                node.label() == Some(name) && node.is_disabled() == disabled && wanted(node)
            });
            nodes.collect()
        };
        let mut found = named(false);
        if found.is_empty() {
            found = named(true);
        }
        let told: Vec<_> = found
            .iter()
            .map(|(_, node)| (node.role(), node.bounds()))
            .collect();
        assert!(found.len() < 2, "{} named {name:?}: {told:?}", found.len());
        found.pop()
    }

    /// Assistive technology asks for `action` of what is named `name`; then the window settles.
    pub(crate) fn ask(&mut self, name: &str, action: egui::accesskit::Action) {
        let found = self.only(name, |_| true).map(|(id, _)| *id);
        self.ask_of(found.unwrap_or_else(|| self.nothing_named(name)), action);
    }

    /// M6.1795: assistive technology presses the button `name` (the menu bar and the menus have rows of the same names);
    /// then the window settles.
    pub(crate) fn press_button(&mut self, name: &str) {
        let is_button = |node: &egui::accesskit::Node| node.role() == egui::accesskit::Role::Button;
        let found = self.only(name, is_button).map(|(id, _)| *id);
        let id = found.unwrap_or_else(|| self.nothing_named(name));
        self.ask_of(id, egui::accesskit::Action::Click);
    }

    /// M6.1795: what assistive technology was told, the other way round: it comes in any order.
    pub(crate) fn told_in_another_order(&mut self) {
        self.nodes.reverse();
    }

    fn nothing_named(&self, name: &str) -> ! {
        let names = self.nodes.iter().filter_map(|(_, node)| node.label());
        panic!("nothing named {name:?}: {:?}", names.collect::<Vec<_>>())
    }

    /// Assistive technology asks for `action` of the node `id`; then the window settles.
    pub(crate) fn ask_of(&mut self, id: egui::accesskit::NodeId, action: egui::accesskit::Action) {
        let request = egui::accesskit::ActionRequest {
            action,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        };
        let _ = self.pass(vec![egui::Event::AccessKitActionRequest(request)]);
        let _ = self.settle();
    }

    /// The names of the last pass's buttons, and whether each can be pressed, after `ctx.enable_accesskit()`.
    pub(crate) fn buttons(&self) -> Vec<(String, bool)> {
        self.nodes
            .iter()
            .filter(|(_, node)| node.role() == egui::accesskit::Role::Button)
            .map(|(_, node)| (node.label().unwrap_or("").to_owned(), !node.is_disabled()))
            .collect()
    }

    /// Whether the last pass painted `text`.
    pub(crate) fn shows(&self, text: &str) -> bool {
        self.shown.iter().any(|(painted, _)| painted == text)
    }

    /// Clicks the last of the texts `text` the last pass painted (a dialog's button is drawn above the window's),
    /// then lets the window settle.
    pub(crate) fn click(&mut self, text: &str) -> &[(String, egui::Rect)] {
        self.click_with(text, egui::PointerButton::Primary)
    }

    /// Right-clicks the last of the texts `text` (its context menu opens), then lets the window settle.
    pub(crate) fn right_click(&mut self, text: &str) -> &[(String, egui::Rect)] {
        let at = self.text_at(text);
        self.click_at(at, egui::PointerButton::Secondary)
    }

    /// Right-clicks the first of the texts `text` painted (a panel's row before the same name in Properties).
    pub(crate) fn right_click_first(&mut self, text: &str) -> &[(String, egui::Rect)] {
        let at = self
            .shown
            .iter()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| panic!("no {text:?} in the window"));
        self.click_at(at, egui::PointerButton::Secondary)
    }

    fn click_with(&mut self, text: &str, which: egui::PointerButton) -> &[(String, egui::Rect)] {
        let at = self.text_at(text);
        self.click_at(at, which)
    }

    /// Presses `which` at `at` and lets it go (a pass each), then lets the window settle.
    pub(crate) fn click_at(
        &mut self,
        at: egui::Pos2,
        which: egui::PointerButton,
    ) -> &[(String, egui::Rect)] {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: which,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = self.pass(vec![egui::Event::PointerMoved(at), button(true)]);
        let _ = self.pass(vec![button(false)]);
        self.settle()
    }
}

impl Window {
    /// Presses `key` with `modifiers` held (held keys are their own event, as the platform sends them), then lets the
    /// window settle.
    pub(crate) fn press(
        &mut self,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) -> &[(String, egui::Rect)] {
        self.press_times(key, modifiers, 1)
    }

    /// M6.1764: the panels floated from now on are windows of their own, as the system shows them (else egui draws them
    /// inside the main one), 600 by 400 points; what each gets in its next pass is put in what is returned.
    pub(crate) fn own_windows(&self) -> OwnEvents {
        let sent = OwnEvents::default();
        let to_them = std::rc::Rc::clone(&sent);
        self.ctx.set_embed_viewports(false);
        egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            let id = viewport.ids.this;
            let events = to_them.borrow_mut().remove(&id).unwrap_or_default();
            let mut input = egui::RawInput {
                viewport_id: id,
                time: Some(ctx.input_for(egui::ViewportId::ROOT, |input| input.time)),
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 400.0),
                )),
                ..Default::default()
            };
            let _ = input.viewports.insert(id, egui::ViewportInfo::default());
            let mut draw = viewport.viewport_ui_cb;
            // (Nothing is painted: its textures go nowhere.)
            ctx.run_ui(input, |ui| draw(ui)).textures_delta.clear();
        });
        sent
    }

    /// M6.1764: `panel` floated into a window of its own ([`Self::own_windows`]); its window.
    pub(crate) fn float_out(&mut self, panel: crate::workspace::Panel) -> egui::ViewportId {
        let place = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(600.0, 400.0));
        let float = craft_behavior::dock::Action::float(panel, place);
        self.app.apply_dock(vec![float]);
        let _ = self.settle();
        let window = crate::framework::tab_window(&self.ctx, panel);
        window
            .filter(|window| *window != egui::ViewportId::ROOT)
            .unwrap_or_else(|| panic!("{panel:?} has no window of its own: {window:?}"))
    }

    /// M6.1742: presses `key` with `modifiers` held `times` times in one pass (as a busy window gets presses made one
    /// quickly after another), then lets the window settle.
    pub(crate) fn press_times(
        &mut self,
        key: egui::Key,
        modifiers: egui::Modifiers,
        times: usize,
    ) -> &[(String, egui::Rect)] {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let mut events = Vec::new();
        if modifiers != egui::Modifiers::NONE {
            events.push(egui::Event::ModifiersChanged(modifiers));
        }
        for _ in 0..times {
            events.extend([event(true), event(false)]);
        }
        if modifiers != egui::Modifiers::NONE {
            events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        }
        let _ = self.pass(events);
        self.settle()
    }

    /// Where `rect` of the menu in the viewer is on the screen: the menu's picture is the canvas (the frame's pixels are
    /// not square, so x and y scale apart). (The largest of them: the Project panel's head has it small.)
    pub(crate) fn on_menu_canvas(&self, rect: disccraft_project::Rect) -> egui::Rect {
        let cached = self
            .app
            .menu_texture
            .as_ref()
            .expect("a menu in the viewer");
        let canvas = self
            .images
            .iter()
            .filter(|(texture, _)| *texture == cached.handle.id())
            .map(|(_, rect)| *rect)
            .max_by(|one, other| one.area().total_cmp(&other.area()))
            .expect("the menu's picture painted");
        crate::menu_editor::to_canvas(rect, (cached.width, cached.height), canvas)
    }

    /// M6.1489: what the Menu Viewer shows (the part of it its menu's picture is clipped to: where the menu and its ground
    /// can be seen, its scroll bars with it).
    pub(crate) fn menu_viewer_shown(&self) -> egui::Rect {
        let cached = self
            .app
            .menu_texture
            .as_ref()
            .expect("a menu in the viewer");
        self.images
            .iter()
            .zip(&self.image_clips)
            .filter(|((texture, _), _)| *texture == cached.handle.id())
            .max_by(|((_, one), _), ((_, other), _)| one.area().total_cmp(&other.area()))
            .map(|(_, clip)| *clip)
            .expect("the menu's picture painted")
    }

    /// Where the last pass painted the last of the texts `text` (its centre).
    pub(crate) fn text_at(&self, text: &str) -> egui::Pos2 {
        self.shown
            .iter()
            .rev()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| {
                let painted: Vec<&String> = self.shown.iter().map(|(painted, _)| painted).collect();
                panic!("no {text:?} in the window: {painted:?}")
            })
    }

    /// Presses the primary button at `from`, moves to `to` in a few steps (a pass each) and lets go there, then lets
    /// the window settle.
    pub(crate) fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) -> &[(String, egui::Rect)] {
        let button = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = self.pass(vec![egui::Event::PointerMoved(from), button(from, true)]);
        for step in 1..=4_u8 {
            let at = from + (to - from) * (f32::from(step) / 4.0);
            let _ = self.pass(vec![egui::Event::PointerMoved(at)]);
        }
        let _ = self.pass(vec![button(to, false)]);
        self.settle()
    }

    /// M6.1352: [`Self::click_at`] with the primary button and `modifiers` held (Shift+click: held keys are their own
    /// event, as the platform sends them).
    pub(crate) fn click_with_keys(
        &mut self,
        at: egui::Pos2,
        modifiers: egui::Modifiers,
    ) -> &[(String, egui::Rect)] {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let _ = self.pass(vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(at),
            button(true),
        ]);
        let _ = self.pass(vec![button(false)]);
        let _ = self.pass(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        self.settle()
    }

    /// M6.1352: [`Self::drag`] with `modifiers` held all the way (a Shift+drag).
    pub(crate) fn drag_with_keys(
        &mut self,
        from: egui::Pos2,
        to: egui::Pos2,
        modifiers: egui::Modifiers,
    ) -> &[(String, egui::Rect)] {
        let button = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let _ = self.pass(vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(from),
            button(from, true),
        ]);
        for step in 1..=4_u8 {
            let at = from + (to - from) * (f32::from(step) / 4.0);
            let _ = self.pass(vec![egui::Event::PointerMoved(at)]);
        }
        let _ = self.pass(vec![button(to, false)]);
        let _ = self.pass(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        self.settle()
    }

    /// Clicks the field showing `field`, selects what it holds, types `typed` over it and presses Enter.
    pub(crate) fn type_into(&mut self, field: &str, typed: &str) -> &[(String, egui::Rect)] {
        let _ = self.click(field);
        let _ = self.press(egui::Key::A, egui::Modifiers::COMMAND);
        let _ = self.pass(vec![egui::Event::Text(typed.to_owned())]);
        self.press(egui::Key::Enter, egui::Modifiers::NONE)
    }
}

/// A file dropped on the window: its path (as the native integration gives it).
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

/// The boxes stroked in the line of the keyboard's mark (Craft's focus colour) in `shape`.
fn focus_marks(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
    let line = egui::Color32::from(crate::theme::FOCUS_OUTLINE);
    match shape {
        egui::Shape::Rect(rect) if rect.stroke.color == line && rect.stroke.width > 0.0 => {
            out.push(rect.rect);
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| focus_marks(shape, out)),
        _ => {}
    }
}

/// The boxes and lines painted (M6.1445): each rect's stroke and its fill, and (M6.1454) each line, path and circle
/// (where it lies and its colour), those of paint chunks moved by the chunk's transform: craft-ui marks a dock tab
/// with the tab's outline as a path, which a look at the rects alone did not see.
fn outlines(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
    let solid = |color: &egui::epaint::ColorMode| match color {
        egui::epaint::ColorMode::Solid(color) => *color,
        egui::epaint::ColorMode::UV(_) => egui::Color32::WHITE,
    };
    match shape {
        egui::Shape::Rect(rect) => {
            if rect.stroke.width > 0.0 {
                out.push((rect.rect, rect.stroke.color));
            }
            if rect.fill.a() > 0 {
                out.push((rect.rect, rect.fill));
            }
        }
        egui::Shape::LineSegment { points, stroke } if stroke.width > 0.0 => {
            out.push((egui::Rect::from_two_pos(points[0], points[1]), stroke.color));
        }
        egui::Shape::Path(path) if path.stroke.width > 0.0 || path.fill.a() > 0 => {
            let color = if path.stroke.width > 0.0 {
                solid(&path.stroke.color)
            } else {
                path.fill
            };
            out.push((egui::Rect::from_points(&path.points), color));
        }
        egui::Shape::Circle(circle) if circle.stroke.width > 0.0 => {
            out.push((
                egui::Rect::from_center_size(circle.center, egui::Vec2::splat(circle.radius * 2.0)),
                circle.stroke.color,
            ));
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| outlines(shape, out)),
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let mut inner = Vec::new();
                outlines(&clipped.shape, &mut inner);
                out.extend(
                    inner
                        .into_iter()
                        .map(|(rect, color)| (clipped.transform_after_tessellation * rect, color)),
                );
            }
        }
        _ => {}
    }
}

/// The pictures painted: a texture and where.
fn images(shape: &egui::Shape, out: &mut Vec<(egui::TextureId, egui::Rect)>) {
    match shape {
        egui::Shape::Mesh(mesh) => out.push((mesh.texture_id, mesh.calc_bounds())),
        egui::Shape::Rect(rect) if rect.brush.is_some() => {
            out.push((rect.fill_texture_id(), rect.rect))
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| images(shape, out)),
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let mut inner = Vec::new();
                images(&clipped.shape, &mut inner);
                out.extend(
                    inner.into_iter().map(|(texture, rect)| {
                        (texture, clipped.transform_after_tessellation * rect)
                    }),
                );
            }
        }
        _ => {}
    }
}

/// A text, or the frame of a button or a field (`text` is empty), the last pass painted only a part of.
#[derive(Debug)]
pub(crate) struct Cut {
    pub(crate) text: String,
    /// The part in sight (where the text is, when none of it is).
    pub(crate) seen: egui::Rect,
    /// It ends in "…" (else its side lies outside of what it is drawn in).
    pub(crate) dots: bool,
}

/// The texts and frames of `shape` that are not whole, the lists' scrolled down or up left out.
fn cuts(shape: &egui::Shape, by: egui::emath::TSTransform, clip: egui::Rect, out: &mut Vec<Cut>) {
    match shape {
        egui::Shape::Text(text) => {
            let rect = by * text.visual_bounding_rect();
            let seen = rect.intersect(clip);
            let in_height = rect.top() < clip.bottom() && rect.bottom() > clip.top();
            let dots = text.galley.elided;
            if rect.is_positive() && in_height && (dots || seen.width() < rect.width() - 1.5) {
                out.push(Cut {
                    text: text.galley.text().to_owned(),
                    seen: if seen.is_positive() { seen } else { rect },
                    dots,
                });
            }
        }
        // A button's or a field's frame (a panel's ground is higher, a line lower).
        egui::Shape::Rect(frame) => {
            let rect = by * frame.visual_bounding_rect();
            let seen = rect.intersect(clip);
            if (16.0..36.0).contains(&rect.height())
                && seen.is_positive()
                && seen.width() < rect.width() - 3.0
            {
                out.push(Cut {
                    text: String::new(),
                    seen,
                    dots: false,
                });
            }
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| cuts(shape, by, clip, out)),
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let by = by * clipped.transform_after_tessellation;
                cuts(&clipped.shape, by, clipped.clip_rect.intersect(clip), out);
            }
        }
        _ => {}
    }
}

/// The texts painted (what they say, where they are seen: inside the clip rectangle).
fn texts(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => {
            let rect = text.visual_bounding_rect().intersect(clip);
            if rect.is_positive() {
                out.push((text.galley.text().to_owned(), rect));
            }
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, clip, out)),
        // The egui fork's paint chunks: their shapes moved by the chunk's transform and clipped by its rectangle.
        egui::Shape::PaintChunk(shapes) => {
            for clipped in shapes.iter() {
                let mut inner = Vec::new();
                texts(&clipped.shape, egui::Rect::EVERYTHING, &mut inner);
                for (text, rect) in inner {
                    let rect = (clipped.transform_after_tessellation * rect)
                        .intersect(clipped.clip_rect)
                        .intersect(clip);
                    if rect.is_positive() {
                        out.push((text, rect));
                    }
                }
            }
        }
        _ => {}
    }
}
