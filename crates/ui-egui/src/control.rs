//! The running application's control channel (M9.74, M9.82): `disccraft --control <PORT>` lets MCP clients
//! (`disccraft-cli mcp --bridge`), tests and scripts drive the open window, on the control channel the Craft apps
//! share (craft-libs' craft-automation: its loopback server and sign-in, its UI-thread channel and its synthetic
//! input).
//!
//! The server listens on 127.0.0.1 only, and only when `DISCCRAFT_CONTROL_TOKEN` holds a 64-hex-character session
//! token, which a client gives when it connects (craft-automation's `ControlClient`). Requests are JSON objects, one
//! per line; each is queued to the UI thread, which runs it on the next pass against the session the window shows,
//! and the reply goes back on the same connection.
//!
//! Methods (`params` an object):
//! - `ping`: `{app, version}`.
//! - `status`: the project's file, whether it has unsaved changes, the status bar's text, the interface language,
//!   whether the timeline viewer plays (`playing`, M6.711: what a real Space did, seen from outside), and what runs
//!   (`job`: `build`, `writing`, `transcode` or null).
//! - `command` (or the Craft apps' `engine.execute`) `{command, params}`: an engine command, as `disccraft-cli exec`
//!   and the headless MCP run it, but on the window's project (undoable there, and the window shows the change). What
//!   the window's own menus would not do now is refused (M6.965): a change while a build or a disc writing runs,
//!   another project while a transcode runs or over unsaved changes (`discardChanges` drops them).
//! - `inspect`: `project.inspect` and `project.check` of the window's project.
//! - `screenshot`: the main window as a PNG (`{png: base64, width, height}`).
//! - `ui.click`, `ui.move`, `ui.drag`, `ui.wheel`, `ui.key`, `ui.release`, `ui.type`, `ui.focus`, `ui.drop`: input as
//!   the Craft apps take it (craft-automation's synthetic input, screen points); the reply comes once the window
//!   has handled it.
//! - DiscCraft's own (M9.82): `ui.select` `{kind, id}` (a project item, as the Project panel selects it), `ui.show`
//!   `{panel}` (a panel to the front), `ui.action` `{action}` (a menu command, by its name in the code),
//!   `ui.preview` (`preview.open`'s parameters: the Project Preview opens there), `ui.remote` `{key}` (a key of the
//!   Project Preview's remote: Up, Down, Left, Right, Enter, Title, Menu, Popup, Next, Previous) and
//!   `ui.closePreview`.
//!
//! A reply is `{"ok": true, "result": …}` or `{"ok": false, "error": "…"}`.

use crate::i18n::tlf;
use craft_automation::control::{ControlChannel, ControlRequest, Reply};
use craft_automation::server::Listening;
use craft_ui::runtime::windows::WindowHost;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The environment variable that holds the session token (64 hexadecimal characters). An environment variable shares
/// it with the owner's bridge process without putting it on a command line or in a file.
pub const TOKEN_VAR: &str = "DISCCRAFT_CONTROL_TOKEN";

/// How long a screenshot waits for the window's picture.
const SCREENSHOT_WAIT: Duration = Duration::from_secs(10);

/// The window's picture as it arrives: PNG bytes and the size, or why there is none.
type Picture = Arc<Mutex<Option<Result<(Vec<u8>, [usize; 2]), String>>>>;

/// The running control channel: the server, the requests it queued for the window, and the screenshots waiting for
/// the window's picture.
pub struct Control {
    channel: ControlChannel,
    listening: Listening,
    shots: Vec<PendingShot>,
    /// Requests seen while the window was hidden, for its next pass ([`Self::waits`]).
    seen: Vec<ControlRequest>,
    /// M6.1663: the requests that wait for the edits put off, or for what is asked ahead of the files a command names, and
    /// those that came after them, in the order they came ([`crate::app::DiscCraftApp::control_waits`]).
    held: VecDeque<ControlRequest>,
}

impl Control {
    /// Where it listens.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.listening.addr
    }

    /// Whether something waits for a pass of the window: a request, or what an earlier one began.
    pub(crate) fn waits(&mut self) -> bool {
        while let Some(request) = self.channel.next_request() {
            self.seen.push(request);
        }
        !self.seen.is_empty()
            || !self.held.is_empty()
            || !self.shots.is_empty()
            || self.channel.waiting() > 0
    }
}

/// A screenshot asked for: the request, and where the window's picture arrives.
struct PendingShot {
    request: ControlRequest,
    picture: Picture,
    asked: Instant,
}

impl PendingShot {
    /// Answers the request once the picture is there (or the wait is over); gives it back while it is still due.
    fn settle(self, channel: &mut ControlChannel) -> Option<Self> {
        let arrived = self.picture.lock().ok().and_then(|mut slot| slot.take());
        let reply = match arrived {
            Some(Ok((png, [width, height]))) => Ok(json!({
                "png": craft_mcp_server::base64(&png),
                "width": width,
                "height": height,
            })),
            Some(Err(failure)) => Err(failure),
            None if self.asked.elapsed() > SCREENSHOT_WAIT => {
                Err("the window's picture did not come in time".to_owned())
            }
            None => return Some(self),
        };
        channel.settle(self.request, Reply::from_result(reply), None, 0.0);
        None
    }
}

/// What a request gets: a reply (now, or once the input it queued is handled), or the window's picture later.
enum Answer {
    Now(Reply),
    Picture(Picture),
}

impl crate::app::DiscCraftApp {
    /// Starts the control channel on 127.0.0.1:`port` with the token in [`TOKEN_VAR`] (`disccraft --control <PORT>`)
    /// and returns where it listens.
    ///
    /// # Errors
    /// Without a valid token, or when the port cannot be had.
    pub fn start_control(&mut self, ctx: &egui::Context, port: u16) -> Result<SocketAddr, String> {
        let token = std::env::var(TOKEN_VAR).ok();
        let started = start(ctx, port, token.as_deref()).inspect_err(|failure| {
            crate::help::log(&format!("no control channel: {failure}"));
            self.status = tlf!("No control channel: {error}", error = failure);
        })?;
        let address = started.address();
        crate::help::log(&format!("control channel on {address}"));
        self.control = Some(started);
        Ok(address)
    }

    /// Every pass, before the panels: runs the requests that came in, in their order. M6.1663: from one that waits for the
    /// edits put off, or for what is asked ahead of the files it names ([`Self::control_waits`]), they wait for a later pass,
    /// and the window goes on meanwhile; their replies come once they are run.
    pub(crate) fn serve_control(&mut self, ui: &mut egui::Ui) {
        let Some(mut control) = self.control.take() else {
            return;
        };
        let _ = control.waits();
        let mut came = std::mem::take(&mut control.held);
        came.extend(std::mem::take(&mut control.seen));
        while let Some(request) = came.pop_front() {
            if self.control_waits(&request) {
                control.held.push_back(request);
                control.held.append(&mut came);
                break;
            }
            match self.control_answer(ui, &request) {
                Answer::Now(reply) => control.channel.settle(request, reply, None, 0.0),
                Answer::Picture(picture) => control.shots.push(PendingShot {
                    request,
                    picture,
                    asked: Instant::now(),
                }),
            }
        }
        self.control = Some(control);
    }

    /// Every pass, at its end: answers the input the requests queued once the window has handled it (the input
    /// this pass carried counts as handled), and the screenshots whose picture is in.
    pub(crate) fn finish_control(&mut self, ctx: &egui::Context) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        let host = WindowHost::of(ctx);
        control.channel.poll_input(&host);
        let shots = std::mem::take(&mut control.shots);
        control.shots = shots
            .into_iter()
            .filter_map(|shot| shot.settle(&mut control.channel))
            .collect();
        if control.channel.waiting() > 0 || !control.shots.is_empty() || !control.held.is_empty() {
            // The picture, or the queued input, comes with a later pass (M6.1663: and a request that waits is run then).
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// M6.1663: whether `request` waits before it is run, off the window's thread: a command or `inspect` while edits are put
    /// off until their files are read ([`Self::put_off`]: it comes after them, as it did), and a command while what it asks
    /// of the video and sound files it names (`path`, `paths`) is asked ahead ([`disccraft_build::ask_ahead`], begun here; in
    /// the headless test window, which waits for its files, it is asked as the command is run). The window's thread made
    /// those put off waiting for their files, and the command read its files there: the window stood still, and could not
    /// be closed while a drive did not answer.
    pub(crate) fn control_waits(&self, request: &ControlRequest) -> bool {
        let command = matches!(request.method.as_str(), "command" | "engine.execute");
        if !command && request.method != "inspect" {
            return false;
        }
        if !self.put_off.is_empty() {
            return true;
        }
        if !command || self.wait_reads {
            return false;
        }
        let params = &request.params;
        let id = params
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // (M6.1725: a Replace opens its new file, as a timeline does: it was asked only what an import asks, and opened on
        // the window's thread.)
        let what = if id.starts_with("timeline.") || id == "asset.setPath" {
            disccraft_build::Ahead::Timeline
        } else {
            disccraft_build::Ahead::Import
        };
        let named = named_files(params.get("params"));
        named
            .iter()
            .for_each(|path| disccraft_build::ask_ahead(path, what));
        if named
            .iter()
            .any(|path| disccraft_build::asking_ahead(path, what))
        {
            return true;
        }
        // (And then how long the sound plays of a video an import or a Replace marks (M6.1394): it was worked out on
        // the window's thread as the command ran, which read all of a program stream. Whether a file's sound may play
        // on so is known once it is asked ahead: that reads its head.)
        if !matches!(id, "asset.import" | "asset.setPath") {
            return false;
        }
        // (Each file's is begun, not only the first's.)
        let looking: Vec<bool> = named
            .iter()
            .map(|path| disccraft_build::look_at_sound_end(path))
            .collect();
        looking.contains(&true)
    }

    /// M6.1675: answers the requests that wait ([`Self::control_waits`]), and those come since, with an error, and runs none
    /// of them: Exit in the dialog that waits for the edits put off leaves out what is not made yet. They were run after it,
    /// on the project DiscCraft closed without asking about them.
    pub(crate) fn leave_out_held_requests(&mut self) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        let _ = control.waits();
        let mut left = std::mem::take(&mut control.held);
        left.extend(std::mem::take(&mut control.seen));
        for request in left {
            let why =
                "not made: DiscCraft was closed with Exit, which leaves out what is not made yet";
            control
                .channel
                .settle(request, Reply::from_result(Err(why.to_owned())), None, 0.0);
        }
    }

    /// One request, run on the window's project.
    fn control_answer(&mut self, ui: &mut egui::Ui, request: &ControlRequest) -> Answer {
        let ctx = ui.ctx().clone();
        let params = &request.params;
        let now = |result: Result<Value, String>| Answer::Now(Reply::from_result(result));
        match request.method.as_str() {
            "ping" => now(Ok(
                json!({ "app": "DiscCraft", "version": disccraft_project::version::text() }),
            )),
            "status" => now(Ok(json!({
                "project": self.session.path.as_ref().map(|path| path.to_string_lossy().into_owned()),
                "unsaved": self.session.dirty,
                // M6.1132: where the transcodes of a project not saved yet are, which its first save takes along (the
                // bridge checks that folder too). M6.1356: those of the channel's builds when the window's builds
                // kept none.
                "cache": self
                    .unsaved_cache()
                    .filter(|own| own.is_dir())
                    .or_else(|| self.session.unsaved_cache().map(std::path::Path::to_path_buf))
                    .or_else(|| self.unsaved_cache())
                    .map(|path| path.to_string_lossy().into_owned()),
                "status": self.status,
                "language": self.language.code(),
                "playing": self.is_playing(),
                "job": self.running_job(),
            }))),
            // (A command that builds may take hours: M6.1092. M6.1367: it waits for what is worked out of a video on a thread of
            // its own, as the command line's does: the window's own commands do not.)
            "command" | "engine.execute" => {
                let _wait = disccraft_build::NoWait::begin(false);
                now(disccraft_platform::awake_during(|| {
                    self.control_command(params)
                }))
            }
            "inspect" => {
                // M6.694: the check reads the documents it needs, waiting for them (as a command does). M6.1367: and what is
                // worked out of a video on a thread of its own.
                let _wait = disccraft_photo::NoWait::begin(false);
                let _wait_media = disccraft_build::NoWait::begin(false);
                let inspect = self.session.execute("project.inspect", &Value::Null);
                let check = self.session.execute("project.check", &Value::Null);
                now(inspect.and_then(|inspect| {
                    check.map(|check| json!({ "inspect": inspect, "check": check }))
                }))
            }
            "screenshot" => Answer::Picture(screenshot(&ctx)),
            method if method.starts_with("ui.") => {
                if let Some(queued) = craft_automation::synthetic::input_method(
                    method,
                    params,
                    &WindowHost::of(&ctx),
                    egui::ViewportId::ROOT,
                    &|_, _| None,
                ) {
                    return match queued {
                        Ok(()) => Answer::Now(Reply::AfterInput),
                        Err(failure) => now(Err(failure)),
                    };
                }
                now(self.control_window(ui, method, params))
            }
            other => now(Err(format!(
                "unknown method `{other}` (ping, status, command, inspect, screenshot, ui.*)"
            ))),
        }
    }

    /// `command`: an engine command on the window's project.
    pub(crate) fn control_command(&mut self, params: &Value) -> Result<Value, String> {
        let id = params
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| "command: a string `command` is required".to_owned())?
            .to_owned();
        let command_params = params.get("params").cloned().unwrap_or(Value::Null);
        if let Some(why) = self.held_command(&id, &command_params) {
            return Err(format!("{id}: {why}"));
        }
        // M6.1413: what the window put off is made first, as the tools wait for what is read (a save, a build or another
        // project went on without it). (M6.1663: the channel's request waits for it first, off this thread: `control_waits`.)
        if !self.put_off.is_empty() {
            self.make_put_off(true);
        }
        // M6.1520: and what is typed in the Properties panel's Name or Button text field, as the window's Ctrl+S takes
        // it (M6.1511): a `file.save` saved the name as it was, and left the project as saved.
        self.commit_typing();
        match (id.as_str(), command_params.get("path")) {
            ("file.open", Some(Value::String(path))) => {
                // As File ▸ Open opens it: the files not found are told, and it is the latest of the recent projects.
                self.open_path(std::path::Path::new(path))
                    .map_err(|error| format!("file.open: {error}"))?;
                Ok(json!({ "path": path }))
            }
            ("file.save" | "file.saveAs", _) => {
                // As File ▸ Save: the panels stay as they are, and a new project takes its transcodes along.
                // (Unless it is told to leave them: M6.1132.)
                let stays = command_params.get("moveCache") == Some(&Value::Bool(false));
                // (M6.1356: the engine's save takes along what the channel's builds kept beside their output; the
                // window takes its own, when that is another folder: each is moved once.)
                let engines = self
                    .session
                    .unsaved_cache()
                    .map(std::path::Path::to_path_buf);
                let unsaved_cache = self
                    .unsaved_cache()
                    .filter(|own| !stays && Some(own) != engines.as_ref());
                let value = self.run_command_for(&id, command_params)?;
                self.adopt_cache(unsaved_cache);
                if let Some(path) = self.session.path.clone() {
                    self.remember(&path);
                    self.remember_build_place();
                }
                Ok(value)
            }
            ("file.new", _) => {
                self.remember_build_place();
                let value = self.run_command_for(&id, command_params)?;
                self.reset_state();
                self.preload_viewers();
                // A project made over the channel takes the start screen's place, as one made from it does.
                self.welcome = crate::welcome::Welcome::default();
                Ok(value)
            }
            _ => self.run_command_for(&id, command_params),
        }
    }

    /// What runs now, for `status`.
    fn running_job(&self) -> Option<&'static str> {
        if self.disc.is_writing() {
            Some("writing")
        } else if self.build_job.is_running() {
            Some("build")
        } else if self.transcode_job.is_running() {
            Some("transcode")
        } else {
            None
        }
    }

    /// Why a command of the channel is not run now; `None` when it is. M6.965: as the window itself goes. While a
    /// build runs or a disc is written, the Build Progress dialog keeps everything from being changed; while
    /// Transcode Now or Render runs, no other project, build or transcode begins; and another project asks about
    /// unsaved changes first, which nobody answers here: the caller saves them, or gives `discardChanges`.
    fn held_command(&self, id: &str, params: &Value) -> Option<String> {
        let replaces = matches!(id, "file.new" | "file.open");
        let converts = matches!(id, "build.start" | "build.transcode" | "build.revert");
        let changes = disccraft_engine::find_command(id).is_some_and(|spec| spec.journal)
            || id.starts_with("edit.")
            || id.starts_with("file.")
            // Written into the media file, which the build reads.
            || id == "asset.setMetadata";
        match self.running_job() {
            Some(job @ ("build" | "writing")) if changes || converts => {
                let what = if job == "build" {
                    "a build is running"
                } else {
                    "a disc is being written"
                };
                return Some(format!(
                    "{what} in the window, so the project cannot be changed now; wait until `status` says `job` is \
                     null"
                ));
            }
            Some("transcode") if replaces || converts => {
                return Some(
                    "a transcode of this project is running in the window; wait until `status` says `job` is null"
                        .to_owned(),
                );
            }
            _ => {}
        }
        let discards = params.get("discardChanges") == Some(&Value::Bool(true));
        (replaces && self.session.dirty && !discards).then(|| {
            "the project in the window has unsaved changes; save them first (file.save, or file.saveAs with a \
             path), or give \"discardChanges\": true to lose them"
                .to_owned()
        })
    }

    /// DiscCraft's own window methods (M9.82), as the manual's capture script takes the same steps.
    fn control_window(
        &mut self,
        ui: &mut egui::Ui,
        method: &str,
        params: &Value,
    ) -> Result<Value, String> {
        let text = |key: &str| {
            params
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{method}: a string `{key}` is required"))
        };
        match method {
            "ui.select" => {
                let kind = text("kind")?;
                let id = params.get("id").and_then(Value::as_u64).unwrap_or(0);
                let chosen = crate::doc_capture::selection(kind, id)
                    .ok_or_else(|| format!("ui.select: no item kind `{kind}`"))?;
                self.select(chosen);
            }
            "ui.show" => {
                let name = text("panel")?;
                let panel = crate::workspace::Panel::ALL
                    .into_iter()
                    .find(|panel| format!("{panel:?}") == name)
                    .ok_or_else(|| format!("ui.show: no panel `{name}`"))?;
                self.show_panel(panel);
            }
            // M6.965: under the Build Progress dialog, the window's menus cannot be used.
            "ui.action" | "ui.preview" if self.job_running() => {
                return Err(format!(
                    "{method}: a build or a disc writing is running in the window; wait until `status` says `job` is \
                     null"
                ));
            }
            "ui.action" => {
                let name = text("action")?;
                let action = crate::actions::Action::ALL
                    .into_iter()
                    .find(|action| format!("{action:?}") == name)
                    .ok_or_else(|| format!("ui.action: no action `{name}`"))?;
                // M6.1706: a row of the Object menu that the panel in use greys, with why.
                if let Some(why) = self.object_row_refusal(action) {
                    return Err(format!("ui.action: {why}"));
                }
                self.run_action(ui, action);
            }
            "ui.preview" => {
                self.open_project_preview(params.clone());
                if self.project_preview.is_none() {
                    // Why it did not open, as the status bar says it.
                    return Err(format!("ui.preview: {}", self.status));
                }
            }
            "ui.remote" => {
                let name = text("key")?;
                // `None`: the chapter buttons, Next and Previous.
                let key = match name {
                    "Next" | "Previous" => None,
                    _ => Some(
                        crate::doc_capture::remote_key(name)
                            .ok_or_else(|| format!("ui.remote: no remote key `{name}`"))?,
                    ),
                };
                if self.project_preview.is_none() {
                    return Err(
                        "ui.remote: the Project Preview is not open (ui.preview opens it)"
                            .to_owned(),
                    );
                }
                match key {
                    Some(key) => self.send_remote(key),
                    None => self.capture_chapter_key(name == "Next"),
                }
            }
            "ui.closePreview" => self.close_project_preview_window(ui.ctx()),
            other => {
                return Err(format!(
                    "unknown method `{other}` (ui.click, ui.move, ui.drag, ui.wheel, ui.key, ui.release, ui.type, \
                     ui.focus, ui.drop, ui.select, ui.show, ui.action, ui.preview, ui.remote, ui.closePreview)"
                ));
            }
        }
        ui.ctx().request_repaint();
        Ok(json!({}))
    }
}

/// The control channel on 127.0.0.1:`port` (0: a free port) with `token`, waking the window through `ctx`'s host;
/// once the last connection has gone, the server releases what its injected input still holds down.
/// M6.1663: the video and sound files the parameters of a command name (`path`, `paths`).
fn named_files(params: Option<&Value>) -> Vec<std::path::PathBuf> {
    let Some(params) = params else {
        return Vec::new();
    };
    let one = params.get("path").and_then(Value::as_str).into_iter();
    let many = params
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    one.chain(many.filter_map(Value::as_str))
        .map(std::path::PathBuf::from)
        .filter(|path| {
            matches!(
                disccraft_project::AssetKind::guess_from_path(path),
                disccraft_project::AssetKind::Video | disccraft_project::AssetKind::Audio
            )
        })
        .collect()
}

fn start(ctx: &egui::Context, port: u16, token: Option<&str>) -> Result<Control, String> {
    let Some(token) = token.filter(|token| craft_automation::security::is_hex256(token)) else {
        return Err(format!(
            "{TOKEN_VAR} must hold 64 hexadecimal characters (a random session token)"
        ));
    };
    // The server compares a client's token with its lower-case copy (a client may give it in either case).
    let (requests, listening) =
        craft_automation::server::listen(port, token.to_ascii_lowercase(), WindowHost::of(ctx))
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AddrInUse {
                    format!("127.0.0.1:{port} is in use by another program; choose a free port")
                } else {
                    format!("127.0.0.1:{port}: {error}")
                }
            })?;
    Ok(Control {
        channel: ControlChannel::new(requests),
        listening,
        shots: Vec::new(),
        seen: Vec::new(),
        held: VecDeque::new(),
    })
}

/// Asks the window for its picture; it arrives in the returned slot on a later pass.
fn screenshot(ctx: &egui::Context) -> Picture {
    let picture: Picture = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&picture);
    let callback = egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
        let png = crate::doc_capture::png_of(&image, None).map(|png| (png, image.size));
        if let Ok(mut slot) = slot.lock() {
            *slot = Some(png);
        }
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
    picture
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;
    use craft_automation::client::ControlClient;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn no_server_without_a_valid_token() {
        let ctx = egui::Context::default();
        for token in [None, Some("short"), Some(&*"g".repeat(64))] {
            assert!(start(&ctx, 0, token).is_err(), "{token:?}");
        }
    }

    /// A wrong token is refused, the token in capitals is the same token, and the port is free again once the
    /// channel has gone (M9.94: craft-automation's server).
    #[test]
    fn a_connection_signs_in_with_the_token() {
        let ctx = egui::Context::default();
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let address = app.control.as_ref().unwrap().address();
        assert!(ControlClient::connect(address, &TOKEN.replace('0', "f")).is_err());
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, &TOKEN.to_ascii_uppercase()).unwrap();
            client.call("ping", json!({}))
        });
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while !client.is_finished() && Instant::now() < deadline {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.serve_control(ui);
                app.finish_control(ui.ctx());
            });
            output.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(5));
        }
        let pong = client.join().unwrap().unwrap();
        assert_eq!(pong["app"], "DiscCraft");
        assert_eq!(pong["version"], disccraft_project::version::text());
        app.control = None;
        std::net::TcpListener::bind(address).expect("the port is free once the channel has gone");
    }

    /// Runs `calls` from a client thread against `app`'s channel while the window's passes go on.
    fn exchange(
        app: &mut crate::app::DiscCraftApp,
        ctx: &egui::Context,
        calls: Vec<(&'static str, Value)>,
    ) -> Vec<Result<Value, String>> {
        let address = app.control.as_ref().unwrap().address();
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, TOKEN).unwrap();
            calls
                .into_iter()
                .map(|(method, params)| client.call(method, params))
                .collect::<Vec<_>>()
        });
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while !client.is_finished() && Instant::now() < deadline {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.serve_control(ui);
                app.finish_control(ui.ctx());
            });
            output.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(5));
        }
        client.join().unwrap()
    }

    /// M6.1663: commands on the channel while an import waits for a drive that does not answer, and one that imports a file
    /// of that drive, wait off the window's thread: the window goes on (and could be closed), and their replies come once
    /// the import is made, the file asked and they after it, in the order they came. The window's thread waited for them:
    /// a pass as long as the drive did not answer.
    #[test]
    fn commands_wait_for_what_is_read_while_the_window_goes_on() {
        let mark = "channel-off-the-window";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let paths = ["a", "b"].map(|name| dir.join(format!("{mark}-{name}.m2v")));
        for path in &paths {
            crate::evening_tests::video(path, 5);
        }
        let mut window = crate::ui_test::Window::new();
        window.app.new_project();
        window.app.wait_reads = false;
        let _ = window.settle();
        window.app.control = Some(start(&window.ctx, 0, Some(TOKEN)).unwrap());
        let address = window.app.control.as_ref().unwrap().address();
        let never = Duration::from_secs(60 * 60);
        disccraft_transcode::troubled_reads_for_tests(mark, never, Some(u64::MAX));
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window
                .app
                .import_dropped(std::slice::from_ref(&paths[0]), Vec::new());
        }
        let put_off = window.app.put_off.len();
        let second = paths[1].clone();
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, TOKEN).unwrap();
            let named = client.call(
                "command",
                json!({ "command": "disc.setName", "params": { "name": "Tool" } }),
            );
            let imported = client.call(
                "command",
                json!({ "command": "asset.import", "params": { "path": second } }),
            );
            (named, imported, client.call("status", json!({})))
        });
        // (The drive answers in a while, told on a thread of its own: a pass waited for it on the window's thread.)
        let answers = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        });
        let (began, mut longest, mut passes) = (Instant::now(), Duration::ZERO, 0);
        while !client.is_finished() {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let pass = Instant::now();
            let _ = window.pass(Vec::new());
            longest = longest.max(pass.elapsed());
            passes += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        answers.join().unwrap();
        let (named, imported, status) = client.join().unwrap();
        let names = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            let assets = project.assets.values().map(|asset| asset.name.clone());
            (project.settings.name.clone(), assets.collect::<Vec<_>>())
        };
        let made = names(&window);
        let mut undone = Vec::new();
        for _ in 0..3 {
            let _ = window.run("edit.undo", json!({}));
            undone.push(names(&window));
        }
        let asset = |name: &str| format!("{mark}-{name}");
        assert_eq!(put_off, 1);
        assert!(named.is_ok() && imported.is_ok(), "{named:?} {imported:?}");
        assert_eq!(status.unwrap()["unsaved"], true);
        assert!(longest < Duration::from_secs(1), "{longest:?}");
        assert!(passes > 20, "{passes}");
        assert_eq!(made, ("Tool".to_owned(), vec![asset("a"), asset("b")]));
        // Made in order: the import put off, the name, the import of the channel.
        assert_eq!(undone[0], ("Tool".to_owned(), vec![asset("a")]));
        assert_ne!(undone[1].0, "Tool");
        assert_eq!(undone[1].1, vec![asset("a")]);
        assert!(undone[2].1.is_empty());
    }

    /// M6.1725: a Replace the channel sends (`asset.setPath`) of a file a drive answers slowly waits off the window's
    /// thread while its new file is opened and asked ahead there, as a timeline's, and how long its sound plays (the
    /// window goes on), and its reply comes once it is made, the asset pointed at the file, as before. So does an
    /// import of such a file (`asset.import`) for its sound. Both were asked only what an import asks, and the window's
    /// thread read all of a program stream then.
    #[test]
    fn a_replace_the_channel_sends_opens_its_file_off_the_windows_thread() {
        let mark = "m1725-channel-replace";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let old = dir.join("old.m2v");
        crate::evening_tests::video(&old, 2);
        let new = dir.join(format!("{mark}.mpg"));
        let other = dir.join(format!("{mark}-import.mpg"));
        if !crate::replace_reads_tests::program_stream(&new, 2, 4)
            || !crate::replace_reads_tests::program_stream(&other, 2, 4)
        {
            return;
        }
        let mut window = crate::ui_test::Window::new();
        window.app.new_project();
        let asset = window.run("asset.import", json!({ "path": old }))["asset"]
            .as_u64()
            .unwrap();
        window.app.wait_reads = false;
        let _ = window.settle();
        window.app.control = Some(start(&window.ctx, 0, Some(TOKEN)).unwrap());
        let address = window.app.control.as_ref().unwrap().address();
        let never = Duration::from_secs(60 * 60);
        disccraft_transcode::count_reads_for_tests();
        // (The file of each command is the one read slowly: once the asset is pointed at the new file, the window reads its
        // head for whether it is a movie shown to the end of its sound, a reading of its own.)
        let mut send = |command: &str, params: Value, file: &std::path::Path| {
            let mark = file.file_name().unwrap().to_string_lossy().into_owned();
            disccraft_transcode::troubled_reads_for_tests(&mark, never, Some(u64::MAX));
            let before = disccraft_transcode::reads_here_for_tests().bytes;
            let command = command.to_owned();
            let client = std::thread::spawn(move || {
                let mut client = ControlClient::connect(address, TOKEN).unwrap();
                client.call("command", json!({ "command": command, "params": params }))
            });
            // (The drive answers in a while.)
            let answers = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                disccraft_transcode::troubled_reads_for_tests(&mark, Duration::ZERO, None);
            });
            let (began, mut longest) = (Instant::now(), Duration::ZERO);
            while !client.is_finished() {
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                let pass = Instant::now();
                let _ = window.pass(Vec::new());
                longest = longest.max(pass.elapsed());
                std::thread::sleep(Duration::from_millis(5));
            }
            answers.join().unwrap();
            let read = disccraft_transcode::reads_here_for_tests().bytes - before;
            (client.join().unwrap(), read, longest)
        };
        let replaced = send(
            "asset.setPath",
            json!({ "asset": asset, "path": new }),
            &new,
        );
        let imported = send("asset.import", json!({ "path": other }), &other);
        let size = |path: &std::path::Path| std::fs::metadata(path).unwrap().len();
        let project = &window.app.session.project;
        let file = project
            .assets
            .get(&disccraft_project::AssetId(asset))
            .map(|asset| std::path::PathBuf::from(&asset.path));
        let marked = |path: &std::path::Path| {
            project
                .assets
                .values()
                .find(|asset| std::path::Path::new(&asset.path) == path)
                .map(|asset| (asset.sound_past_pictures, asset.sound_unknown))
        };
        println!(
            "M1725 replace read {} of {} ({:?}), import read {} of {} ({:?}) on the window's thread",
            replaced.1,
            size(&new),
            replaced.2,
            imported.1,
            size(&other),
            imported.2,
        );
        assert!(
            replaced.0.is_ok() && imported.0.is_ok(),
            "{replaced:?} {imported:?}"
        );
        assert_eq!(file.as_deref(), Some(new.as_path()));
        // (The sound plays 4 seconds: 2 on after the pictures.)
        assert_eq!(
            (marked(&new), marked(&other)),
            (Some((true, false)), Some((true, false)))
        );
        assert!(
            replaced.2.max(imported.2) < Duration::from_secs(1),
            "{replaced:?} {imported:?}"
        );
        assert!(
            replaced.1 < size(&new) / 2,
            "{} of {}",
            replaced.1,
            size(&new)
        );
        assert!(
            imported.1 < size(&other) / 2,
            "{} of {}",
            imported.1,
            size(&other)
        );
    }

    /// M6.1675: Exit in the dialog that waits for an import (of a drive that does not answer) leaves out a command the
    /// channel sent meanwhile, which waited behind it: its reply says so, and nothing of it is made. It was made after the
    /// Exit, on the project DiscCraft was closing without asking about it (a project with no changes before it).
    #[test]
    fn exit_leaves_out_a_command_that_waits() {
        let mark = "channel-left-at-exit";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let path = dir.join(format!("{mark}.m2v"));
        crate::evening_tests::video(&path, 5);
        let mut window = crate::ui_test::Window::new();
        window.app.language = crate::i18n::Language::En;
        window.app.new_project();
        window.app.wait_reads = false;
        let _ = window.settle();
        window.app.control = Some(start(&window.ctx, 0, Some(TOKEN)).unwrap());
        let address = window.app.control.as_ref().unwrap().address();
        let never = Duration::from_secs(60 * 60);
        disccraft_transcode::troubled_reads_for_tests(mark, never, Some(u64::MAX));
        {
            let _pass = disccraft_build::NoWait::begin(true);
            window
                .app
                .import_dropped(std::slice::from_ref(&path), Vec::new());
        }
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, TOKEN).unwrap();
            client.call(
                "command",
                json!({ "command": "disc.setName", "params": { "name": "Tool" } }),
            )
        });
        let began = Instant::now();
        while window
            .app
            .control
            .as_ref()
            .is_some_and(|control| control.held.is_empty())
        {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let decided = window.app.close_decision();
        let _ = window.settle();
        let _ = window.click(crate::i18n::tl!("Exit"));
        while !client.is_finished() {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let reply = client.join().unwrap();
        let name = window.app.session.project.settings.name.clone();
        let closing = window.app.allow_close;
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
        let began = Instant::now();
        while disccraft_transcode::warming(&path) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(decided, craft_ui::shell::embed::CloseDecision::Hold);
        assert!(
            reply
                .as_ref()
                .is_err_and(|error| error.contains("not made")),
            "{reply:?}"
        );
        assert_ne!(name, "Tool");
        assert!(closing, "closed, there being no changes");
    }

    /// A command on the channel runs on the window's project, undoably, and `status` says the project changed.
    #[test]
    fn a_command_runs_on_the_windows_project() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let menus = app.session.project.menus.len();
        let replies = exchange(
            &mut app,
            &ctx,
            vec![
                (
                    "command",
                    json!({ "command": "menu.create", "params": { "name": "Main" } }),
                ),
                ("status", json!({})),
                ("command", json!({ "command": "no.such" })),
                ("nothing", json!({})),
                (
                    "engine.execute",
                    json!({ "command": "menu.create", "params": { "name": "B" } }),
                ),
            ],
        );
        assert_eq!(replies.len(), 5, "{replies:?}");
        assert!(replies[0].is_ok(), "{replies:?}");
        assert_eq!(app.session.project.menus.len(), menus + 2);
        assert_eq!(replies[1].as_ref().unwrap()["unsaved"], true);
        assert_eq!(replies[1].as_ref().unwrap()["playing"], false);
        assert!(replies[2].is_err());
        assert!(replies[3].as_ref().unwrap_err().contains("unknown method"));
        // The window's own Undo takes them back.
        assert!(app.run_command("edit.undo", json!({})).is_some());
        assert!(app.run_command("edit.undo", json!({})).is_some());
        assert_eq!(app.session.project.menus.len(), menus);
    }

    /// A project made over the channel takes the start screen's place, as one made from it does; a panel comes to
    /// the front and an item is selected as the window's own steps do it.
    #[test]
    fn the_windows_steps_run_on_the_channel() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        assert!(app.welcome.open, "the start screen is up at first");
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let replies = exchange(
            &mut app,
            &ctx,
            vec![
                (
                    "command",
                    json!({ "command": "file.new", "params": { "kind": "dvd", "standard": "ntsc" } }),
                ),
                (
                    "command",
                    json!({ "command": "menu.create", "params": { "name": "M" } }),
                ),
                ("ui.select", json!({ "kind": "none" })),
                ("ui.show", json!({ "panel": "Flowchart" })),
                ("ui.show", json!({ "panel": "Nowhere" })),
                ("ui.remote", json!({ "key": "Sideways" })),
                ("ui.preview", json!({})),
                ("ui.remote", json!({ "key": "Enter" })),
            ],
        );
        assert!(replies[0].is_ok() && replies[1].is_ok(), "{replies:?}");
        assert!(!app.welcome.open);
        assert!(replies[2].is_ok() && replies[3].is_ok(), "{replies:?}");
        assert!(replies[4].as_ref().unwrap_err().contains("no panel"));
        assert!(replies[5].as_ref().unwrap_err().contains("no remote key"));
        // A disc with no title cannot be previewed: the reply says why, and the remote has nothing to press.
        assert!(
            replies[6].as_ref().unwrap_err().starts_with("ui.preview: "),
            "{replies:?}"
        );
        assert!(replies[7].as_ref().unwrap_err().contains("not open"));
        assert!(app.project_preview.is_none());
    }

    /// The errors of `replies`, `None` for one that was answered.
    fn refusals(replies: &[Result<Value, String>]) -> Vec<Option<&str>> {
        replies
            .iter()
            .map(|reply| reply.as_ref().err().map(String::as_str))
            .collect()
    }

    /// M6.1132: `status` says where the transcodes of a project not saved yet are, and its first save takes them along,
    /// unless it is told to leave them (`disccraft-cli mcp --bridge` tells it so when it may not write there).
    #[test]
    fn a_first_save_leaves_the_transcodes_when_told_to() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        for moves in [false, true] {
            let dir = disccraft_test_support::TempDir::new("control-cache").unwrap();
            let mut app = crate::app::DiscCraftApp::new(&ctx);
            app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
            app.build_path = dir.join("out").to_string_lossy().into_owned();
            let cache = app.unsaved_cache().unwrap();
            assert!(cache.starts_with(dir.path()), "{}", cache.display());
            std::fs::create_dir_all(&cache).unwrap();
            let path = dir.join("Trip.dcproj");
            let replies = exchange(
                &mut app,
                &ctx,
                vec![
                    ("status", json!({})),
                    (
                        "command",
                        json!({ "command": "file.saveAs", "params": { "path": path, "moveCache": moves } }),
                    ),
                ],
            );
            assert_eq!(
                replies[0].as_ref().unwrap()["cache"],
                json!(cache.to_string_lossy())
            );
            assert!(replies[1].is_ok(), "{replies:?}");
            assert_eq!(cache.exists(), !moves);
            assert_eq!(dir.join("Trip.cache").exists(), moves);
        }
    }

    /// M6.1356: the first save over the channel takes along the transcodes that builds over the channel kept beside
    /// their output (the engine's save does), and those of the window's builds at its Location, each folder once; also
    /// File ▸ Save As… in the window. `status` says the channel's when the window's builds kept none.
    #[test]
    fn a_first_save_takes_the_channels_transcodes_along() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let command =
            |id: &str, params: Value| ("command", json!({ "command": id, "params": params }));
        let keep = |cache: &std::path::Path| {
            std::fs::create_dir_all(cache).unwrap();
            std::fs::write(cache.join("c.m2v"), b"m2v").unwrap();
        };
        // [the channel's build elsewhere, at the window's Location, saved from the window's menu]
        for case in 0..3 {
            let dir = disccraft_test_support::TempDir::new("control-channel-cache").unwrap();
            let mut app = crate::app::DiscCraftApp::new(&ctx);
            app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
            app.build_path = dir.join("out").to_string_lossy().into_owned();
            let at = if case == 1 {
                dir.join("out")
            } else {
                dir.join("chan")
            };
            // (An empty project builds nothing; what counts is where its transcodes go.)
            let _ = exchange(
                &mut app,
                &ctx,
                vec![command(
                    "build.start",
                    json!({ "output": "folder", "path": at }),
                )],
            );
            let channels = app.session.unsaved_cache().unwrap().to_path_buf();
            assert!(channels.starts_with(&at), "{}", channels.display());
            assert_eq!(case == 1, app.unsaved_cache().as_ref() == Some(&channels));
            keep(&channels);
            let path = dir.join("Trip.dcproj");
            if case == 2 {
                let window = app.unsaved_cache().unwrap();
                keep(&window);
                app.save_project_to(&ctx, &path, true, None);
                assert!(!window.exists());
            } else {
                let replies = exchange(
                    &mut app,
                    &ctx,
                    vec![
                        ("status", json!({})),
                        command("file.saveAs", json!({ "path": path })),
                    ],
                );
                assert_eq!(
                    replies[0].as_ref().unwrap()["cache"],
                    json!(channels.to_string_lossy())
                );
                assert!(replies[1].is_ok(), "{replies:?}");
            }
            assert!(dir.join("Trip.cache").join("DVD").join("c.m2v").is_file());
            // (In the window's menu, its own went first, and the channel's stays where it was.)
            assert_eq!(channels.exists(), case == 2, "{case}");
            assert_eq!(app.session.unsaved_cache(), None);
        }
    }

    /// M6.965: another project over the channel does not lose the window's unsaved changes: it is refused until they
    /// are saved or given up. It went through without a word. An opened project is the latest of the recent ones, as
    /// from the menu, and saving keeps the panels as they are.
    #[test]
    fn unsaved_changes_are_not_lost_to_the_channel() {
        let dir = disccraft_test_support::TempDir::new("control-unsaved").unwrap();
        let (kept, other) = (dir.join("Kept.dcproj"), dir.join("Other.dcproj"));
        let mut session = disccraft_engine::Session::new();
        let _ = session.save(Some(&other)).unwrap();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let command =
            |id: &str, params: Value| ("command", json!({ "command": id, "params": params }));
        let replies = exchange(
            &mut app,
            &ctx,
            vec![
                command("file.new", json!({ "kind": "dvd" })),
                command("menu.create", json!({ "name": "Main" })),
                command("file.open", json!({ "path": &other })),
                command("file.new", json!({})),
            ],
        );
        let refused = refusals(&replies);
        assert_eq!(refused[..2], [None, None], "{replies:?}");
        for why in &refused[2..] {
            let why = why.expect("refused");
            assert!(
                why.contains("unsaved changes") && why.contains("discardChanges"),
                "{why}"
            );
        }
        assert_eq!(app.session.project.menus.len(), 1);
        assert!(app.session.dirty);

        app.build_path = "D:/Discs/Here".to_owned();
        let replies = exchange(
            &mut app,
            &ctx,
            vec![command("file.saveAs", json!({ "path": &kept }))],
        );
        assert_eq!(refusals(&replies), [None]);
        assert_eq!(app.build_path, "D:/Discs/Here", "saving resets nothing");

        let replies = exchange(
            &mut app,
            &ctx,
            vec![
                command("file.open", json!({ "path": &other })),
                command("menu.create", json!({ "name": "Given up" })),
                command(
                    "file.open",
                    json!({ "path": &kept, "discardChanges": true }),
                ),
                command("file.open", json!({ "path": dir.join("Gone.dcproj") })),
                ("status", json!({})),
            ],
        );
        assert_eq!(refusals(&replies)[..3], [None, None, None]);
        assert!(replies[3].is_err(), "{replies:?}");
        assert_eq!(app.session.path.as_deref(), Some(kept.as_path()));
        assert_eq!(app.session.project.menus.len(), 1);
        assert_eq!(app.recent.first(), Some(&kept));
        let status = replies[4].as_ref().unwrap();
        assert_eq!(
            (&status["unsaved"], &status["job"]),
            (&json!(false), &Value::Null)
        );
    }

    /// M6.1706 (docs/encore-behavior.md 9.160): `ui.action` with a row of the Object menu while a panel that greys it is
    /// the one in use answers why (before, it answered `{}` and did nothing); other rows, and the Layers panel in use,
    /// are as before.
    #[test]
    fn an_object_row_the_panel_in_use_greys_is_refused_with_why() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let made = app
            .run_command("menu.create", json!({ "name": "Main" }))
            .unwrap();
        let menu = disccraft_project::MenuId(made["menu"].as_u64().unwrap());
        for label in ["One", "Two"] {
            assert!(
                app.run_command("menu.addButton", json!({ "menu": menu.0, "label": label }))
                    .is_some()
            );
        }
        app.set_button_selection(menu, vec![0, 1]);
        let action = |name: &str| ("ui.action", json!({ "action": name }));
        app.active_panel = Some(crate::workspace::Panel::Menus);
        let replies = exchange(
            &mut app,
            &ctx,
            vec![action("AlignTop"), action("SpecifyLink"), action("Undo")],
        );
        let why = "`AlignTop` is a row of the Object menu, grey while the Menus panel is the one in use (as in Encore); \
                   click in the Menu Viewer or the Layers panel first (ui.click)";
        assert_eq!(
            refusals(&replies),
            [
                Some(format!("ui.action: {why}").as_str()),
                Some(format!("ui.action: {}", why.replace("AlignTop", "SpecifyLink")).as_str()),
                None
            ]
        );
        app.active_panel = Some(crate::workspace::Panel::Layers);
        app.set_button_selection(menu, vec![0, 1]);
        let replies = exchange(&mut app, &ctx, vec![action("AlignTop")]);
        assert_eq!(refusals(&replies), [None]);
    }

    /// M6.965: while a build runs the window lets nothing be changed, and neither does the channel; while Transcode
    /// Now runs, only another project, a build and another transcode wait.
    #[test]
    fn the_channel_changes_nothing_under_a_running_build() {
        let dir = disccraft_test_support::TempDir::new("control-build").unwrap();
        let path = dir.join("Project.dcproj");
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        assert!(
            app.run_command("menu.create", json!({ "name": "Main" }))
                .is_some()
        );
        let command =
            |id: &str, params: Value| ("command", json!({ "command": id, "params": params }));
        let build = json!({ "output": "folder", "path": dir.join("Out") });
        let replaced = vec![
            command("file.new", json!({ "discardChanges": true })),
            command(
                "file.open",
                json!({ "path": &path, "discardChanges": true }),
            ),
            command("build.start", build.clone()),
            command("build.transcode", build),
        ];
        let mut changed = replaced.clone();
        changed.extend([
            command("menu.create", json!({ "name": "B" })),
            command("edit.undo", json!({})),
            command("file.saveAs", json!({ "path": &path })),
            ("ui.action", json!({ "action": "Undo" })),
            ("ui.preview", json!({})),
        ]);

        app.build_job.begin();
        let refused = changed.len();
        changed.extend([command("menu.list", json!({})), ("status", json!({}))]);
        let replies = exchange(&mut app, &ctx, changed);
        for reply in &replies[..refused] {
            assert!(
                reply.as_ref().unwrap_err().contains("running"),
                "{replies:?}"
            );
        }
        assert_eq!(refusals(&replies[refused..]), [None, None]);
        assert_eq!(replies[refused + 1].as_ref().unwrap()["job"], "build");
        assert_eq!(app.session.project.menus.len(), 1);
        assert!(
            app.build_job.is_running(),
            "the window still follows its build"
        );
        app.build_job.finish(Err("stopped".to_owned()));

        app.transcode_job.begin();
        let refused = replaced.len();
        let mut calls = replaced;
        calls.push(command("menu.create", json!({ "name": "B" })));
        let replies = exchange(&mut app, &ctx, calls);
        for reply in &replies[..refused] {
            assert!(
                reply.as_ref().unwrap_err().contains("running"),
                "{replies:?}"
            );
        }
        assert_eq!(refusals(&replies[refused..]), [None]);
        assert_eq!(app.session.project.menus.len(), 2);
        assert!(!path.exists());
    }

    /// Synthetic input goes through the Craft apps' input methods: a malformed request is refused before anything
    /// is queued.
    #[test]
    fn input_is_the_craft_apps() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let replies = exchange(
            &mut app,
            &ctx,
            vec![
                ("ui.click", json!({ "x": "left" })),
                ("ui.nothing", json!({})),
            ],
        );
        assert!(replies[0].is_err(), "{replies:?}");
        assert!(replies[1].as_ref().unwrap_err().contains("unknown method"));
    }

    /// Input on the channel reaches the window as a person's does: Ctrl+Z (the platform's command key) runs Edit ▸
    /// Undo, and the reply comes once the window has handled the key.
    #[test]
    fn a_key_on_the_channel_reaches_the_windows_shortcuts() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut app = crate::app::DiscCraftApp::new(&ctx);
        app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let address = app.control.as_ref().unwrap().address();
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, TOKEN).unwrap();
            let new =
                json!({ "command": "file.new", "params": { "kind": "dvd", "standard": "ntsc" } });
            let probe = json!({ "command": "menu.create", "params": { "name": "Probe" } });
            [
                client.call("command", new),
                client.call("command", probe),
                client.call("ui.key", json!({ "key": "Z", "command": true })),
            ]
        });
        let has_probe = |app: &crate::app::DiscCraftApp| {
            app.session
                .project
                .menus
                .values()
                .any(|menu| menu.name == "Probe")
        };
        let mut probe_seen = false;
        let deadline = Instant::now() + disccraft_test_support::LONGEST_WAIT;
        // The whole window runs, as the desktop app runs it; a few passes more once the client is done.
        let mut after = 0;
        while after < 5 && Instant::now() < deadline {
            if client.is_finished() {
                after += 1;
            }
            app.framework_input(&ctx);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.ui(ui));
            output.textures_delta.clear();
            probe_seen |= has_probe(&app);
            std::thread::sleep(Duration::from_millis(5));
        }
        let replies = client.join().unwrap();
        assert!(replies.iter().all(Result::is_ok), "{replies:?}");
        assert!(probe_seen, "the menu was made");
        assert!(!has_probe(&app), "Ctrl+Z took the menu back");
    }

    /// M6.998: messages no client of DiscCraft's sends (items that are not there, places past any screen, values of
    /// another type, nested and very long ones): each gets its answer, and the window is drawn after it.
    #[test]
    fn odd_messages_are_answered_and_the_window_goes_on() {
        let mut window = crate::ui_test::Window::new();
        let _ = window.timeline_with_video();
        let _ = window.run("menu.create", json!({ "name": "M" }));
        let ctx = window.ctx.clone();
        window.app.control = Some(start(&ctx, 0, Some(TOKEN)).unwrap());
        let address = window.app.control.as_ref().unwrap().address();
        let odd = [
            json!(null),
            json!(-1),
            json!(1e308),
            json!(u64::MAX),
            json!("\u{202e}\0"),
            json!("x".repeat(100_000)),
            json!([[[[[]]]]]),
            json!({ "a": { "b": [1, "c"] } }),
        ];
        let mut calls: Vec<(&str, Value)> = Vec::new();
        for kind in [
            "asset",
            "timeline",
            "menu",
            "slideshow",
            "playlist",
            "chapterPlaylist",
            "folder",
            "thing",
        ] {
            for id in [0, 1, 99, u64::MAX] {
                calls.push(("ui.select", json!({ "kind": kind, "id": id })));
            }
        }
        for value in &odd {
            for method in ["ui.click", "ui.move", "ui.wheel"] {
                calls.push((method, json!({ "x": value, "y": value, "dy": value })));
            }
            calls.push(("ui.select", json!({ "kind": "menu", "id": value })));
            calls.push(("ui.type", json!({ "text": value })));
            calls.push(("ui.key", json!({ "key": value })));
            calls.push(("ui.drop", json!({ "paths": [value], "x": 10, "y": 10 })));
            calls.push((
                "ui.drag",
                json!({ "from": value, "to": value, "steps": value }),
            ));
            calls.push((
                "ui.preview",
                json!({ "menu": value, "title": value, "timeline": value }),
            ));
            for method in ["ui.preview", "ui.show", "ui.remote", "command", "nothing"] {
                calls.push((method, value.clone()));
            }
            calls.push(("command", json!({ "command": value, "params": value })));
            calls.push((
                "command",
                json!({ "command": "menu.create", "params": value }),
            ));
        }
        let sent = calls.len();
        let answered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&answered);
        let client = std::thread::spawn(move || {
            let mut client = ControlClient::connect(address, TOKEN).unwrap();
            calls
                .into_iter()
                .filter(|(method, params)| {
                    let taken = client.call(method, params.clone()).is_ok();
                    let _ = counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    taken
                })
                .count()
        });
        // Until every answer has come, each in at most `LONGEST_WAIT` (M6.1369: all of them in a minute, which a machine
        // whose every processor was busy ran past with nothing wrong: each answer waits for a pass of the window).
        let (mut heard, mut since) = (0, Instant::now());
        while !client.is_finished() {
            let now = answered.load(std::sync::atomic::Ordering::SeqCst);
            if now != heard {
                (heard, since) = (now, Instant::now());
            }
            assert!(
                since.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "an answer did not come ({heard} of {sent})"
            );
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(1));
        }
        let taken = client.join().unwrap();
        assert!(taken > 0 && taken < sent, "{taken} of {sent}");
        let _ = window.settle();
        assert!(window.shows("M"), "{:?}", window.shown);
    }

    /// The window's picture goes out as a PNG.
    #[test]
    fn the_windows_picture_is_a_png() {
        let image = egui::ColorImage::new([3, 2], vec![egui::Color32::RED; 6]);
        let png = crate::doc_capture::png_of(&image, None).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
