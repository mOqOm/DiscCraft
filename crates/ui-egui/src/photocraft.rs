//! Craft アプリとの連携（Encore の Photoshop / Audition / After Effects / Premiere との連携にあたる）。
//!
//! - 編集 ▸ メニューを PhotoCraft で編集（Shift+Ctrl+M）: メニューをレイヤー付きの PSD（背景、テキスト、ボタン
//!   ごとの `(+)` グループと `(=1)` ハイライト）に書き出して PhotoCraft で開き、保存されたら `menu.applyPsd` で
//!   反映する。メニューの背景が既にその PSD なら、その写しを開く。M6.1305 から Encore と同じく、開くのは
//!   `<名前>_temp.psd` で、反映のたびに前の版と保存した版を `<名前>_temp.psd#<n>B.psd` / `#<n>A.psd` に残す。
//! - 編集 ▸ オリジナルを編集（Ctrl+E）: アセットを作ったアプリで開く（音声は SoundCraft、画像は PhotoCraft、
//!   ビデオは FilmCraft か EffectCraft）。保存されたら読み直す。
//! - メニュー ▸ EffectCraft コンポジションを作成…: メニューの PSD を EffectCraft のコンポジションにし、レンダー
//!   キューに `<メニュー> モーション.mp4` を入れて開く。レンダーされたら `menu.applyMotion` でモーション
//!   メニューの背景にする。
//!
//! アプリが見つからないときは、ファイルをシステムの既定のアプリで開く。

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use disccraft_project::{AssetId, AssetKind, Menu, MenuBackground, MenuId, VideoStandard};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One of the Craft apps DiscCraft works with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CraftApp {
    Photo,
    Sound,
    Effect,
    Film,
    /// M6.507: the disc label's layout.
    Design,
}

impl CraftApp {
    /// The app's name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            CraftApp::Photo => "PhotoCraft",
            CraftApp::Sound => "SoundCraft",
            CraftApp::Effect => "EffectCraft",
            CraftApp::Film => "FilmCraft",
            CraftApp::Design => "DesignCraft",
        }
    }

    /// The program's file name without extension.
    fn program(self) -> &'static str {
        match self {
            CraftApp::Photo => "photocraft",
            CraftApp::Sound => "soundcraft",
            CraftApp::Effect => "effectcraft",
            CraftApp::Film => "filmcraft",
            CraftApp::Design => "designcraft",
        }
    }

    /// The environment variable that names the program (to use one installed elsewhere).
    fn variable(self) -> &'static str {
        match self {
            CraftApp::Photo => "DISCCRAFT_PHOTOCRAFT",
            CraftApp::Sound => "DISCCRAFT_SOUNDCRAFT",
            CraftApp::Effect => "DISCCRAFT_EFFECTCRAFT",
            CraftApp::Film => "DISCCRAFT_FILMCRAFT",
            CraftApp::Design => "DISCCRAFT_DESIGNCRAFT",
        }
    }

    /// The apps that edit an asset of `kind`, first choice first (Encore's Edit Original opens the app that made it).
    pub(crate) fn for_asset(kind: AssetKind) -> &'static [CraftApp] {
        match kind {
            AssetKind::Audio => &[CraftApp::Sound],
            AssetKind::Image => &[CraftApp::Photo],
            AssetKind::Video => &[CraftApp::Film, CraftApp::Effect],
            AssetKind::Subtitle | AssetKind::Other => &[],
        }
    }
}

/// What a watched file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditTarget {
    /// A menu's PSD (Edit Menu in PhotoCraft).
    Menu(MenuId),
    /// An asset's own file (Edit Original).
    Asset(AssetId),
    /// The movie EffectCraft renders for a menu (a motion menu).
    Motion(MenuId),
}

/// A file being edited in another app, watched for saves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExternalEdit {
    pub(crate) target: EditTarget,
    pub(crate) path: PathBuf,
    /// The file's time when it was last applied (or written).
    pub(crate) applied: Option<SystemTime>,
    /// A new time and size seen once; applied when the next check sees the same (the editor has finished writing).
    pub(crate) pending: Option<(SystemTime, u64)>,
    /// M6.1615: a menu's PSD as it opened, for the `#<n>B` its first save keeps ([`DiscCraftApp::keep_before`]).
    pub(crate) before: Option<Opened>,
}

/// M6.1615: the bytes of a menu's PSD as it opened in the other app (at most [`MOST_HELD`]).
#[derive(Clone, PartialEq)]
pub(crate) struct Opened(Vec<u8>);

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Opened({} bytes)", self.0.len())
    }
}

/// A Craft app's program: its environment variable, the usual install folders (`ArtCraft\<App>`), or the PATH.
pub(crate) fn find_app(app: CraftApp) -> Option<PathBuf> {
    if !crate::sandbox::allows("look for a Craft app") {
        return None;
    }
    if let Some(path) = std::env::var_os(app.variable()).map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    find_program(app, app.program())
}

/// A Craft app's command-line program (`<app>-cli`), next to the app.
pub(crate) fn find_cli(app: CraftApp) -> Option<PathBuf> {
    let cli = format!("{}-cli", app.program());
    if let Some(folder) = find_app(app).as_deref().and_then(Path::parent) {
        let path = folder.join(format!("{cli}{}", std::env::consts::EXE_SUFFIX));
        if path.is_file() {
            return Some(path);
        }
    }
    find_program(app, &cli)
}

fn find_program(app: CraftApp, program: &str) -> Option<PathBuf> {
    if !crate::sandbox::allows("look for a Craft app's program") {
        return None;
    }
    let exe = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|base| base.is_absolute())
        {
            candidates.push(base.join("ArtCraft").join(app.name()).join(&exe));
            candidates.push(
                base.join("Programs")
                    .join("ArtCraft")
                    .join(app.name())
                    .join(&exe),
            );
            candidates.push(base.join(app.name()).join(&exe));
        }
    }
    // (On Windows it would be a folder of whatever drive DiscCraft was started on.)
    if cfg!(target_os = "macos") {
        candidates.push(
            PathBuf::from("/Applications")
                .join(format!("{}.app", app.name()))
                .join("Contents")
                .join("MacOS")
                .join(&exe),
        );
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .or_else(|| disccraft_project::program_on_path(&exe))
}

/// `path` in full, as another program is given it: one that begins with `-` would be an option there.
pub(crate) fn full_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A file name made from a menu name (characters a file name cannot hold become "_").
pub(crate) fn file_name_for(name: &str) -> String {
    // M6.1510: as every name DiscCraft makes a file's after (`CON_` for a menu named `CON`, a name cut to what a
    // folder keeps), without the dots and spaces at its start too.
    let name = name.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    disccraft_project::file_stem_for(name, "menu")
}

/// Whether `path` names a layered document PhotoCraft edits and DiscCraft reads back as a menu: a PSD / PSB file
/// or a PhotoCraft document (`.pcraft`).
fn is_psd_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["psd", "psb", "pcraft"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// The time and size of a file, if it exists.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// What to do once a menu's PSD is written on its thread (M6.750).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PsdThen {
    /// Open it in PhotoCraft and take it back when it is saved there (Edit Menu in PhotoCraft).
    Edit(MenuId),
    /// Say where it was saved (Save Menu as File…).
    Saved,
    /// Make an EffectCraft composition of it and open that (Create EffectCraft Composition…).
    Composition(MenuId),
}

/// A menu's PSD being written on a thread of its own (M6.750): PhotoCraft's PSD writer takes some 30 ms on a quiet
/// machine but seconds while a build keeps every processor busy, and the window would wait for it.
pub(crate) struct PsdWrite {
    then: PsdThen,
    path: PathBuf,
    result: std::sync::mpsc::Receiver<Result<(), String>>,
}

/// What a Craft app is started with to edit the file at `path`. FilmCraft given only a media file starts as its
/// "At Startup" setting says (by default its Home with the demo project) and imports the file there, so it is
/// told to start with an empty project that holds just the file.
fn edit_args(app: CraftApp, path: &Path) -> Vec<std::ffi::OsString> {
    let mut args = Vec::new();
    if app == CraftApp::Film {
        args.push(std::ffi::OsString::from("--empty"));
    }
    args.push(full_path(path).into_os_string());
    args
}

/// M6.1305: what the name of the PSD a menu is edited in ends in, before its extension (Encore's `_temp.PSD`).
const TEMP: &str = "_temp";

/// The most versions of a menu's PSD that are looked through for the next number ([`next_kept`]).
const MOST_KEPT: usize = 100_000;

/// M6.1615: the largest menu PSD held as it opened until its first save ([`DiscCraftApp::keep_before`]); a larger one
/// keeps its `#<n>B` as it opens.
const MOST_HELD: u64 = 256 * 1024 * 1024;

/// M6.1305: the name a menu's PSD named `name` is edited under ([`DiscCraftApp::edit_menu_in_photocraft`]): its own,
/// without what an edit added (`Main_temp.psd#2A.psd` and `Main_temp.psd` are Main's).
pub(crate) fn edit_base(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let pattern = format!("{TEMP}.");
    let base = match lower.find(&pattern) {
        Some(at) if lower.get(at..).is_some_and(|rest| rest.contains('#')) => name.get(..at),
        _ => {
            let stem = Path::new(name)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(name);
            let cut = stem.len().saturating_sub(TEMP.len());
            match stem.get(cut..) {
                Some(end) if end.eq_ignore_ascii_case(TEMP) => stem.get(..cut),
                _ => Some(stem),
            }
        }
    };
    match base.map(str::trim) {
        Some(base) if !base.is_empty() => base.to_owned(),
        _ => "menu".to_owned(),
    }
}

/// M6.1305: a version kept of the menu edited in `temp`, as Encore names it: `<temp>#<number><side>.<ext>` beside it
/// (`Main_temp.psd#1A.psd`: A as saved, B as before).
pub(crate) fn kept_path(temp: &Path, number: u32, side: char) -> PathBuf {
    let name = temp
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = temp
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("psd");
    temp.with_file_name(format!("{name}#{number}{side}.{ext}"))
}

/// M6.1305: the number of the next edit of the menu edited in `temp`: one more than the highest kept as saved
/// (`#<n>A`) beside it, from 1.
pub(crate) fn next_kept(temp: &Path) -> u32 {
    let name = temp
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let prefix = format!("{name}#");
    let highest = temp
        .parent()
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .take(MOST_KEPT)
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().to_string_lossy().to_lowercase();
            let rest = file.strip_prefix(&prefix)?;
            let (number, _) = rest.split_once("a.")?;
            number.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0);
    highest.saturating_add(1)
}

/// `<folder>/<base>.<ext>`, or `<base> 2.<ext>`, `<base> 3.<ext>`, … when that is taken.
pub(crate) fn unique_path(folder: &Path, base: &str, ext: &str) -> PathBuf {
    unique_path_besides(folder, base, ext, &[])
}

/// [`unique_path`], also passing over the paths in `taken` (files being written, not there yet: M6.752).
pub(crate) fn unique_path_besides(
    folder: &Path,
    base: &str,
    ext: &str,
    taken: &[&Path],
) -> PathBuf {
    let mut path = folder.join(format!("{base}.{ext}"));
    let mut number = 2_u32;
    while (path.exists() || taken.contains(&path.as_path())) && number < 1000 {
        path = folder.join(format!("{base} {number}.{ext}"));
        number = number.saturating_add(1);
    }
    path
}

impl PsdWrite {
    /// Whether it is Save Menu as File…, which nothing in the project waits for.
    pub(crate) fn is_saving(&self) -> bool {
        self.then == PsdThen::Saved
    }
}

impl DiscCraftApp {
    /// 編集 ▸ メニューを PhotoCraft で編集. M6.1305, as Encore's Edit Menu in Photoshop (docs/encore-behavior.md 9.73):
    /// what is opened is `<name>_temp.psd` in the project's folder for the other apps, never the PSD the menu follows
    /// (a copy of it, when it shows the menu as it is; else the menu written anew).
    pub(crate) fn edit_menu_in_photocraft(&mut self, id: MenuId) {
        let Some(menu) = self.session.project.menu(id).cloned() else {
            return;
        };
        // Once: a second press while the PSD is written does not write another.
        if self
            .psd_writes
            .iter()
            .any(|write| write.then == PsdThen::Edit(id))
        {
            return;
        }
        let folder = match self.craft_folder() {
            Ok(folder) => folder,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        if let Some(source) = self.menu_psd(&menu) {
            let name = source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ext = source
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("psd")
                .to_owned();
            let temp = self.edit_temp_path(&folder, &edit_base(&name), &ext, id, Some(&source));
            match std::fs::copy(&source, &temp) {
                Ok(_) => {
                    self.session.made_file(&temp);
                    self.open_menu_psd(id, temp);
                }
                Err(error) => self.status = format!("{}: {error}", temp.display()),
            }
            return;
        }
        let temp = self.edit_temp_path(&folder, &file_name_for(&menu.name), "psd", id, None);
        self.start_menu_psd(&menu, temp, PsdThen::Edit(id));
    }

    /// M6.1305: where menu `id` is edited, `<base>_temp.<ext>` in `folder` (Encore's name), or `<base> 2_temp.<ext>`, …
    /// while that one is another menu's (being written, or followed for saves) or the PSD it is copied from.
    fn edit_temp_path(
        &self,
        folder: &Path,
        base: &str,
        ext: &str,
        id: MenuId,
        source: Option<&Path>,
    ) -> PathBuf {
        let writing = self.files_being_written();
        let taken = |path: &Path| {
            writing.contains(&path)
                || source == Some(path)
                || self
                    .external_edits
                    .iter()
                    .any(|edit| edit.path == path && edit.target != EditTarget::Menu(id))
        };
        let mut path = folder.join(format!("{base}{TEMP}.{ext}"));
        let mut number = 2_u32;
        while taken(&path) && number < 1000 {
            path = folder.join(format!("{base} {number}{TEMP}.{ext}"));
            number = number.saturating_add(1);
        }
        path
    }

    /// M6.1305: keeps the menu as it is before it is edited in `temp` (watched for menu `menu`), as Encore keeps it once
    /// the edit is taken in: `<temp>#<n>B.<ext>`, n the number of the edit ([`next_kept`]). M6.1615
    /// (docs/encore-behavior.md 9.147): as Encore's, only when a save is taken in ([`Self::keep_edited`]), so an edit not
    /// saved leaves nothing beside `temp`: the PSD as it opened is held until then (PhotoCraft saves over `temp`). A PSD
    /// larger than [`MOST_HELD`] is kept as it opens, as before.
    fn keep_before(&mut self, menu: MenuId, temp: &Path) {
        let held = std::fs::metadata(temp)
            .ok()
            .filter(|found| found.len() <= MOST_HELD)
            .and_then(|_| std::fs::read(temp).ok());
        let Some(bytes) = held else {
            let before = kept_path(temp, next_kept(temp), 'B');
            if std::fs::copy(temp, &before).is_ok() {
                self.session.made_file(&before);
            }
            return;
        };
        if let Some(edit) = self
            .external_edits
            .iter_mut()
            .find(|edit| edit.target == EditTarget::Menu(menu) && edit.path == temp)
        {
            edit.before = Some(Opened(bytes));
        }
    }

    /// M6.1305: keeps the menu PSD saved in `temp` as Encore keeps it, `<temp>#<n>A.<ext>`, and the menu before it as
    /// `#<n>B`: the PSD as it opened for the first save after it opened from here (M6.1615, [`Self::keep_before`]), else
    /// (a second save) the PSD the menu follows. The PSD to take in: the one kept, which no later edit writes over
    /// (`temp` itself when it cannot be kept).
    fn keep_edited(&mut self, menu: MenuId, temp: &Path) -> PathBuf {
        let number = next_kept(temp);
        let before = kept_path(temp, number, 'B');
        let opened = self
            .external_edits
            .iter_mut()
            .find(|edit| edit.target == EditTarget::Menu(menu) && edit.path == temp)
            .and_then(|edit| edit.before.take());
        if !before.exists() {
            let kept = match opened {
                Some(Opened(bytes)) => std::fs::write(&before, bytes).is_ok(),
                None => self
                    .followed_psd(menu)
                    .is_some_and(|followed| std::fs::copy(&followed, &before).is_ok()),
            };
            if kept {
                self.session.made_file(&before);
            }
        }
        let after = kept_path(temp, number, 'A');
        match std::fs::copy(temp, &after) {
            Ok(_) => {
                self.session.made_file(&after);
                after
            }
            Err(_) => temp.to_path_buf(),
        }
    }

    /// The PSD menu `menu` (its first page's) follows, as a file there is.
    fn followed_psd(&self, menu: MenuId) -> Option<PathBuf> {
        let project = &self.session.project;
        let asset = project
            .menu(project.menu_root(menu))?
            .background
            .document()?;
        let path = PathBuf::from(&project.assets.get(&asset)?.path);
        path.is_file().then_some(path)
    }

    /// A new PSD's path in `folder` for a menu named `name`: no file there, nor one still being written (M6.752: two
    /// menus of one name edited one after the other would otherwise both be written to the same file).
    fn new_menu_psd_path(&self, folder: &Path, name: &str) -> PathBuf {
        unique_path_besides(
            folder,
            &file_name_for(name),
            "psd",
            &self.files_being_written(),
        )
    }

    /// The files being written on threads of their own (menu PSDs, M6.750; a Library layer set's layers, M6.753):
    /// not all there yet, so a new file's name passes over them.
    pub(crate) fn files_being_written(&self) -> Vec<&Path> {
        self.psd_writes
            .iter()
            .map(|write| write.path.as_path())
            .chain(
                self.background
                    .iter()
                    .flat_map(|job| job.writes.iter().map(PathBuf::as_path)),
            )
            .collect()
    }

    /// Opens the PSD of menu `id` at `path` in PhotoCraft (else in its default app) and watches it for saves.
    fn open_menu_psd(&mut self, id: MenuId, path: PathBuf) {
        let launched = match find_app(CraftApp::Photo) {
            Some(exe) => std::process::Command::new(exe)
                .arg(full_path(&path))
                .spawn()
                .map(|_| tl!("Opened in PhotoCraft. Save there to update the menu.")),
            None => open_with_default_app(&path)
                .map(|()| tl!("PhotoCraft was not found; the PSD opened in its default app. Save there to update the menu.")),
        };
        match launched {
            Ok(message) => {
                self.watch(EditTarget::Menu(id), path.clone());
                self.keep_before(id, &path);
                self.status = message.to_owned();
            }
            Err(error) => self.status = not_opened_words(&error),
        }
    }

    /// The PSD a menu already follows (its background, after an earlier edit), to open a copy of: when it shows the
    /// menu as it is ([`disccraft_menu::document_shows_menu`]: nothing added and no button moved since).
    fn menu_psd(&self, menu: &Menu) -> Option<PathBuf> {
        // The PSD, also under a motion video (M6.402).
        let path = self.followed_psd(menu.id)?;
        let plain = disccraft_menu::document_shows_menu(&self.session.project, menu);
        (is_psd_path(&path) && plain).then_some(path)
    }

    /// Watches `path` for saves (one watch per target).
    fn watch(&mut self, target: EditTarget, path: PathBuf) {
        self.external_edits.retain(|edit| edit.target != target);
        self.external_edits.push(ExternalEdit {
            target,
            applied: stamp(&path).map(|(time, _)| time),
            path,
            pending: None,
            before: None,
        });
    }

    /// The folder for the files made for other apps: `<project>.menus` next to the project (a temporary folder
    /// before the project is saved).
    pub(crate) fn craft_folder(&self) -> Result<PathBuf, String> {
        let folder = self.session.menu_folder();
        std::fs::create_dir_all(&folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        Ok(folder)
    }

    /// Starts writing the menu as a layered PSD at `path` (a motion menu over its video's first frame) on a thread of
    /// its own (M6.750); [`Self::poll_psd_writes`] does `then` when it is written.
    pub(crate) fn start_menu_psd(&mut self, menu: &Menu, path: PathBuf, then: PsdThen) {
        let wide = crate::menu_editor::menu_aspect(
            menu,
            disccraft_project::frame_size(&self.session.project.settings),
        ) > 1.5;
        let picture = match &menu.background {
            MenuBackground::Video { asset, .. } => self.first_video_frame_pub(*asset, wide),
            _ => None,
        };
        let project = self.session.project.clone();
        let menu = menu.clone();
        let target = path.clone();
        let (send, result) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("menu-psd".to_owned())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    disccraft_menu::export_menu_psd(
                        &project,
                        &menu,
                        picture
                            .as_ref()
                            .map(|(rgb, width, height)| (rgb.as_slice(), *width, *height)),
                        &target,
                    )
                    .map_err(|error| error.to_string())
                }))
                .unwrap_or_else(|_| Err("internal error while writing the PSD".to_owned()));
                let _ = send.send(outcome);
            });
        match started {
            Ok(_) => self.psd_writes.push(PsdWrite { then, path, result }),
            Err(error) => self.status = error.to_string(),
        }
    }

    /// Takes in the menu PSDs written on their threads ([`Self::start_menu_psd`]).
    pub(crate) fn poll_psd_writes(&mut self, ctx: &egui::Context) {
        if self.psd_writes.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        let mut written = Vec::new();
        self.psd_writes.retain(|write| {
            let outcome = match write.result.try_recv() {
                Ok(outcome) => outcome,
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Err("internal error while writing the PSD".to_owned())
                }
            };
            if outcome.is_ok() {
                self.session.made_file(&write.path);
            }
            written.push((write.then, write.path.clone(), outcome));
            false
        });
        for (then, path, outcome) in written {
            match (then, outcome) {
                (_, Err(error)) => self.status = crate::undecoded::error_words(&error),
                (PsdThen::Edit(id), Ok(())) => self.open_menu_psd(id, path),
                (PsdThen::Composition(id), Ok(())) => self.compose_in_effectcraft(id, &path),
                (PsdThen::Saved, Ok(())) => {
                    self.status = tlf!(
                        "Saved the menu as {path}",
                        path = path.display().to_string()
                    );
                }
            }
        }
    }

    /// Waits for the menu PSDs being written and takes them in (tests).
    #[cfg(test)]
    pub(crate) fn finish_psd_writes(&mut self, ctx: &egui::Context) {
        let deadline = std::time::Instant::now() + disccraft_test_support::LONGEST_WAIT;
        while !self.psd_writes.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.poll_psd_writes(ctx);
        }
    }

    /// Whether the file at `path` was opened in another app from here, and is followed ([`Self::poll_external_edits`]).
    pub(crate) fn is_edited_outside(&self, path: &Path) -> bool {
        self.external_edits.iter().any(|edit| edit.path == path)
    }

    /// Looks at the files being edited outside (once a second) and takes in a saved one.
    pub(crate) fn poll_external_edits(&mut self, ctx: &egui::Context) {
        if self.external_edits.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let now = ctx.input(|input| input.time);
        if now - self.external_check < 1.0 {
            return;
        }
        self.external_check = now;

        let mut ready = Vec::new();
        for edit in &mut self.external_edits {
            let Some((time, size)) = stamp(&edit.path) else {
                continue;
            };
            if Some(time) == edit.applied {
                edit.pending = None;
                continue;
            }
            if edit.pending == Some((time, size)) && size > 0 {
                edit.applied = Some(time);
                edit.pending = None;
                ready.push((edit.target, edit.path.clone()));
            } else {
                edit.pending = Some((time, size));
            }
        }
        for (target, path) in ready {
            let path = self.session.edited_outside(&path);
            // M6.1305: a menu takes in the version kept of its PSD (Encore's `#<n>A`).
            let path = match target {
                EditTarget::Menu(menu) => self.keep_edited(menu, &path),
                _ => path,
            };
            // M6.694: the saved file is read first, on a thread of its own (the window goes on meanwhile).
            self.after_reading(vec![path.clone()], move |app| match target {
                EditTarget::Menu(menu) => app.apply_menu_psd(menu, &path),
                EditTarget::Asset(asset) => app.reload_asset(asset),
                EditTarget::Motion(menu) => app.apply_menu_motion(menu, &path),
            });
        }
    }

    fn apply_menu_psd(&mut self, menu: MenuId, path: &Path) {
        let applied = self.run_command(
            "menu.applyPsd",
            json!({ "menu": menu.0, "path": path.to_string_lossy() }),
        );
        let Some(result) = applied else {
            return;
        };
        // The PSD changed on disk: draw the menu and its thumbnails again.
        let asset = result
            .get("asset")
            .and_then(serde_json::Value::as_u64)
            .map(AssetId);
        self.forget_pictures(asset);
        self.status = tl!("Updated the menu from PhotoCraft.").to_owned();
    }

    /// Forgets everything drawn or measured from an asset's file and from the menus, so they are read again.
    pub(crate) fn forget_pictures(&mut self, asset: Option<AssetId>) {
        self.menu_texture = None;
        self.menu_thumbnails.clear();
        if let Some(asset) = asset {
            let _ = self.thumbnails.remove(&asset.0);
            self.last_frames.retain(|(of, _), _| *of != asset.0);
            self.still_thumbs.retain(|(of, _), _| *of != asset.0);
            self.first_frames.retain(|(of, _), _| *of != asset.0);
            self.timed_frames.retain(|(of, _, _), _| *of != asset.0);
            self.bd_mismatch_cache.retain(|(of, _), _| *of != asset.0);
            let _ = self.durations.remove(&asset.0);
            crate::title_formats::forget(asset);
            self.timeline_lengths
                .retain(|_, length| !length.measured(asset.0));
            let _ = self.metadata_cache.remove(&asset.0);
            let _ = self.preview_slides.remove(&asset.0);
            // (Laid out anew, so that its pictures are opened again.)
            self.kept_show = None;
            self.waveforms.forget(asset.0);
            self.clip_thumbs.forget(asset.0);
            self.clip_cache.clear();
            // Kept by the files' paths: one edited in its app has the path it had.
            self.flow_frames.clear();
            self.flow_node_frames.clear();
            self.flow_making = None;
            if self
                .monitor_frame
                .as_ref()
                .is_some_and(|(of, _, _)| *of == asset.0)
            {
                self.monitor_frame = None;
            }
        }
    }

    /// The asset Edit ▸ Edit Original opens: the one chosen in the Project panel, or (M6.1354) the picture of the still
    /// clip chosen in the Timeline Viewer (Encore CS6 has the item there too: docs/encore-behavior.md 9.86).
    pub(crate) fn edit_original_target(&self) -> Option<AssetId> {
        if let crate::app::Selection::Asset(asset) = self.selection {
            return Some(asset);
        }
        let id = self.subtitle_edit_timeline()?;
        let (timeline, crate::timeline_view::ClipPick::Video(clip)) = self.clip_selection? else {
            return None;
        };
        let project = &self.session.project;
        let asset = *project.timeline(id)?.videos().get(clip)?;
        (timeline == id && project.assets.get(&asset)?.kind == AssetKind::Image).then_some(asset)
    }

    /// 編集 ▸ オリジナルを編集: opens an asset in the Craft app that edits it, and reads it again when it is saved.
    pub(crate) fn edit_original(&mut self, id: AssetId) {
        let Some(asset) = self.session.project.assets.get(&id).cloned() else {
            return;
        };
        let path = PathBuf::from(&asset.path);
        if !path.is_file() {
            self.status = tlf!("{name} is offline.", name = asset.name);
            return;
        }
        let app = CraftApp::for_asset(asset.kind)
            .iter()
            .copied()
            .find_map(|app| find_app(app).map(|exe| (app, exe)));
        let launched = match &app {
            Some((app, exe)) => std::process::Command::new(exe)
                .args(edit_args(*app, &path))
                .spawn()
                .map(|_| {
                    tlf!(
                        "Opened {name} in {app}. Save there to update it here.",
                        name = asset.name,
                        app = app.name()
                    )
                }),
            None => open_with_default_app(&path).map(|()| {
                tlf!(
                    "Opened {name} in its default app. Save there to update it here.",
                    name = asset.name
                )
            }),
        };
        match launched {
            Ok(message) => {
                self.watch(EditTarget::Asset(id), path);
                self.status = message;
            }
            Err(error) => self.status = not_opened_words(&error),
        }
    }

    /// An asset's file was saved in another app: read it again.
    pub(crate) fn reload_asset(&mut self, asset: AssetId) {
        self.forget_pictures(Some(asset));
        self.mark_dirty();
        let name = self
            .session
            .project
            .assets
            .get(&asset)
            .map_or_else(String::new, |asset| asset.name.clone());
        self.status = tlf!("Updated {name}.", name = name);
    }

    /// メニュー ▸ EffectCraft コンポジションを作成…: makes an EffectCraft project whose composition is the menu (its
    /// PSD layers, at the disc's frame rate and pixel shape, 10 seconds) with a render of `<menu> モーション.mp4`
    /// queued, and opens it. When the movie is rendered it becomes the menu's background.
    pub(crate) fn create_effectcraft_composition(&mut self, id: MenuId) {
        let Some(menu) = self.session.project.menu(id).cloned() else {
            return;
        };
        if find_app(CraftApp::Effect).is_none() || find_cli(CraftApp::Effect).is_none() {
            self.status = tl!("EffectCraft was not found.").to_owned();
            return;
        }
        if self
            .psd_writes
            .iter()
            .any(|write| write.then == PsdThen::Composition(id))
        {
            return;
        }
        match self.craft_folder() {
            Ok(folder) => {
                let path = self.new_menu_psd_path(&folder, &menu.name);
                self.start_menu_psd(&menu, path, PsdThen::Composition(id));
            }
            Err(error) => self.status = error,
        }
    }

    /// The rest of [`Self::create_effectcraft_composition`] once menu `id`'s PSD is written at `psd`.
    fn compose_in_effectcraft(&mut self, id: MenuId, psd: &Path) {
        let Some(menu) = self.session.project.menu(id).cloned() else {
            return;
        };
        let (Some(app), Some(cli)) = (find_app(CraftApp::Effect), find_cli(CraftApp::Effect))
        else {
            self.status = tl!("EffectCraft was not found.").to_owned();
            return;
        };
        let standard = self.session.project.settings.standard;
        let folder = psd.parent().map(Path::to_path_buf).unwrap_or_default();
        let base = file_name_for(&menu.name);
        let project = unique_path(&folder, &base, "ecproj");
        let movie = folder.join(format!("{base} モーション.mp4"));
        let result = build_effectcraft_project(&cli, psd, &movie, &project, standard)
            .map(|()| (project, movie));
        let (project, movie) = match result {
            Ok(paths) => paths,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        self.session.made_file(&project);
        match std::process::Command::new(app)
            .arg(full_path(&project))
            .spawn()
        {
            Ok(_) => {
                self.watch(EditTarget::Motion(id), movie);
                self.status = tl!(
                    "Opened the menu in EffectCraft. Render it there; the movie becomes the menu's background."
                )
                .to_owned();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    /// EffectCraft rendered a menu's movie: make it the menu's motion background.
    fn apply_menu_motion(&mut self, menu: MenuId, path: &Path) {
        let applied = self.run_command(
            "menu.applyMotion",
            json!({ "menu": menu.0, "path": path.to_string_lossy() }),
        );
        if let Some(result) = applied {
            let asset = result
                .get("asset")
                .and_then(serde_json::Value::as_u64)
                .map(AssetId);
            self.forget_pictures(asset);
            self.status = tl!("Updated the menu's motion from EffectCraft.").to_owned();
        }
    }
}

/// The disc's frame rate and pixel aspect (4:3 DVD pixels) for an EffectCraft composition.
fn composition_shape(standard: VideoStandard) -> (f64, f64) {
    match standard {
        VideoStandard::Ntsc => (30000.0 / 1001.0, 10.0 / 11.0),
        VideoStandard::Pal => (25.0, 59.0 / 54.0),
    }
}

/// The steps for `effectcraft-cli run --args-file`: import the PSD as a composition, set its frame rate, pixel
/// aspect and length, and queue an H.264 render to `movie`.
fn effectcraft_steps(psd: &Path, movie: &Path, standard: VideoStandard) -> Vec<String> {
    let (rate, aspect) = composition_shape(standard);
    vec![
        "file.import".to_owned(),
        json!({ "paths": [psd.to_string_lossy()], "importAs": "composition" }).to_string(),
        "comp.settings".to_owned(),
        json!({ "frameRate": rate, "pixelAspect": aspect, "duration": 10 }).to_string(),
        "renderQueue.add".to_owned(),
        json!({ "format": "h264", "output": movie.to_string_lossy() }).to_string(),
    ]
}

/// Builds the EffectCraft project with its command-line program.
fn build_effectcraft_project(
    cli: &Path,
    psd: &Path,
    movie: &Path,
    project: &Path,
    standard: VideoStandard,
) -> Result<(), String> {
    let steps = project.with_extension("steps.txt");
    std::fs::write(&steps, effectcraft_steps(psd, movie, standard).join("\n"))
        .map_err(|error| format!("{}: {error}", steps.display()))?;
    let output = std::process::Command::new(cli)
        .arg("run")
        .arg("--args-file")
        .arg(&steps)
        .arg("--empty")
        .arg("--save-as")
        .arg(project)
        .output()
        .map_err(|error| format!("{}: {error}", cli.display()))?;
    let _ = std::fs::remove_file(&steps);
    if output.status.success() && project.is_file() {
        Ok(())
    } else {
        // (M6.1439: in the window's language, EffectCraft's words inside; it said "EffectCraft: " and them alone.)
        let message = String::from_utf8_lossy(&output.stderr);
        let message = message.trim();
        Err(if message.is_empty() {
            tl!("EffectCraft could not make the menu's project.").to_owned()
        } else {
            tlf!(
                "EffectCraft could not make the menu's project: {message}",
                message = message
            )
        })
    }
}

/// M6.1439: why a file was not opened in another app or shown in the file manager, in the window's language
/// ([`disccraft_platform::NotOpened`]); the system's own words for the rest.
pub(crate) fn not_opened_words(error: &std::io::Error) -> String {
    use disccraft_platform::NotOpened;
    let Some((path, why)) = disccraft_platform::not_opened(error) else {
        return error.to_string();
    };
    let path = path.display();
    match why {
        NotOpened::NoFile => tl!("There is no file to open").to_owned(),
        NotOpened::NotAFile => tlf!("{path} is not a file, so it is not opened", path = path),
        NotOpened::Program => tlf!(
            "{path} is a program or a script, so DiscCraft does not open it",
            path = path
        ),
        NotOpened::OtherKind => tlf!(
            "{path} is of a kind DiscCraft does not open in other apps (it opens pictures, video, sound, subtitles and disc labels): open it yourself if you know what it is",
            path = path
        ),
        NotOpened::Missing => tlf!("{path} was not found", path = path),
        NotOpened::Denied => tlf!("The system did not let {path} be opened", path = path),
        NotOpened::NoApp => tlf!("No app is set to open {path}", path = path),
    }
}

/// Opens a file in the system's default app for it (M6.578: through the platform crate, without a command shell).
pub(crate) fn open_with_default_app(path: &Path) -> std::io::Result<()> {
    if !crate::sandbox::allows("open a file in its default app") {
        return Err(std::io::Error::other("not opened in the UI sweep"));
    }
    disccraft_platform::open_with_default_app(path)
}

#[cfg(test)]
mod tests {
    use super::{CraftApp, effectcraft_steps, file_name_for, is_psd_path, unique_path};
    use disccraft_project::{AssetKind, VideoStandard};
    use std::path::Path;

    /// M6.750: Edit Menu in PhotoCraft and Save Menu as File… write the PSD on a thread of their own (seconds while
    /// a build keeps the processors busy), once however often Edit Menu is pressed meanwhile, and go on when it is
    /// written: the PSD opened (here kept from happening by the sandbox) or the saving said.
    #[test]
    fn a_menu_psd_is_written_away_from_the_window() {
        let dir = disccraft_test_support::TempDir::new("menu-psd-thread").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.session.path = Some(dir.join("Project.dcproj"));
        let made = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let menu = disccraft_project::MenuId(
            made.get("menu")
                .and_then(serde_json::Value::as_u64)
                .unwrap(),
        );
        let folder = window.app.craft_folder().unwrap();

        window.app.edit_menu_in_photocraft(menu);
        window.app.edit_menu_in_photocraft(menu);
        assert_eq!(window.app.psd_writes.len(), 1);
        window.app.finish_psd_writes(&window.ctx.clone());
        assert!(window.app.psd_writes.is_empty());
        let written: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        // M6.1305: Encore's name for the PSD a menu is edited in.
        assert_eq!(written, ["Main_temp.psd"]);
        assert!(disccraft_photo::psd_page_count(&folder.join("Main_temp.psd")).is_ok());
        // The sandbox kept the PSD from opening in its default app: that is what the status says.
        assert_eq!(window.app.status, "not opened in the UI sweep");

        let saved = dir.join("Saved.psd");
        window.app.save_menu_psd_to(menu, &saved);
        window.app.finish_psd_writes(&window.ctx.clone());
        assert!(disccraft_photo::psd_page_count(&saved).is_ok());
        assert!(
            window.app.status.contains("Saved.psd"),
            "{}",
            window.app.status
        );
    }

    fn number(value: &serde_json::Value, key: &str) -> u64 {
        value.get(key).and_then(serde_json::Value::as_u64).unwrap()
    }

    /// M6.969: a menu's PSD still open in PhotoCraft when another project is opened is not that project's: a save
    /// there became the new project's menu of the same number. Nor are the dialogs, what was picked and what was read
    /// of the first project's items.
    #[test]
    fn another_project_takes_nothing_over_from_the_one_before() {
        let dir = disccraft_test_support::TempDir::new("project-after-project").unwrap();
        let mut window = crate::ui_test::Window::new();
        let menu = |window: &mut crate::ui_test::Window, name: &str| {
            let made = window.run("menu.create", serde_json::json!({ "name": name }));
            disccraft_project::MenuId(number(&made, "menu"))
        };
        let first = menu(&mut window, "Main");
        let psd = dir.join("Main.psd");
        let write = |window: &crate::ui_test::Window| {
            let project = &window.app.session.project;
            let menu = project.menus.values().next().unwrap();
            disccraft_menu::export_menu_psd(project, menu, None, &psd).unwrap();
        };
        write(&window);
        window
            .app
            .watch(super::EditTarget::Menu(first), psd.clone());
        let _ = window.app.first_frames.insert((1, true), None);
        let _ = window
            .app
            .timed_frames
            .insert((1, 0, crate::menu_editor::FrameAsk::Title(1, 1)), None);
        let _ = window.app.menu_thumbnails.insert(1, (0, None));
        window.app.selected_graphics = vec![0];
        window.app.timeline_color_set_dialog = Some(disccraft_project::TimelineId(1));
        let _ = window
            .app
            .heard_audio
            .insert(disccraft_project::TimelineId(1), (1, 0));

        window.app.new_project();
        let second = menu(&mut window, "Other");
        assert_eq!(first, second, "the same number in both projects");
        let _ = window.settle();
        let before = window.app.session.project.clone();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&window);
        for _ in 0..16 {
            let _ = window.pass(Vec::new());
        }
        assert_eq!(window.app.session.project, before, "{}", window.app.status);
        assert!(window.app.first_frames.is_empty() && window.app.timed_frames.is_empty());
        assert!(window.app.heard_audio.is_empty());
        assert!(window.app.selected_graphics.is_empty());
        assert_eq!(window.app.timeline_color_set_dialog, None);
    }

    /// M6.969: what is shown of an asset (here its file's size) follows its file: Edit ▸ Undo of Replace Asset… put
    /// the file back and the replacement's values stayed, and an asset imported after an undone import showed that
    /// one's.
    #[test]
    fn what_is_read_of_an_asset_follows_its_file() {
        let dir = disccraft_test_support::TempDir::new("asset-follows-file").unwrap();
        let (one, other) = (dir.join("one.bmp"), dir.join("other.bmp"));
        std::fs::write(&one, "BM").unwrap();
        std::fs::write(&other, "BM and more").unwrap();
        let mut window = crate::ui_test::Window::new();
        let import = |window: &mut crate::ui_test::Window, path: &Path| {
            let made = window.run("asset.import", serde_json::json!({ "path": path }));
            disccraft_project::AssetId(number(&made, "asset"))
        };
        let size = |window: &mut crate::ui_test::Window, asset| {
            let _ = window.settle_media();
            window.app.asset_probe(asset).size
        };
        let asset = import(&mut window, &one);
        assert_eq!(size(&mut window, asset), Some(2));
        window.app.relink_asset_to(asset, &other);
        assert_eq!(size(&mut window, asset), Some(11));
        window.run("edit.undo", serde_json::json!({}));
        assert_eq!(size(&mut window, asset), Some(2), "undone");
        window.run("edit.redo", serde_json::json!({}));
        assert_eq!(size(&mut window, asset), Some(11), "redone");

        // The number of an undone import goes to the next asset.
        window.run("edit.undo", serde_json::json!({}));
        window.run("edit.undo", serde_json::json!({}));
        assert_eq!(import(&mut window, &other), asset);
        assert_eq!(size(&mut window, asset), Some(11));
    }

    /// M6.752: two menus of one name edited in PhotoCraft one after the other, before either PSD is written, get a
    /// PSD each (both were written to `Main.psd`, and saving it in PhotoCraft changed both menus).
    #[test]
    fn two_menus_of_one_name_get_a_psd_each() {
        let dir = disccraft_test_support::TempDir::new("menu-psd-names").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.session.path = Some(dir.join("Project.dcproj"));
        let mut menus = Vec::new();
        for _ in 0..2 {
            let made = window.run("menu.create", serde_json::json!({ "name": "Main" }));
            let id = made
                .get("menu")
                .and_then(serde_json::Value::as_u64)
                .unwrap();
            menus.push(disccraft_project::MenuId(id));
        }
        let folder = window.app.craft_folder().unwrap();
        for menu in &menus {
            window.app.edit_menu_in_photocraft(*menu);
        }
        window.app.finish_psd_writes(&window.ctx.clone());
        let mut written: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        written.sort();
        // M6.1305: Encore's name for the PSD a menu is edited in.
        assert_eq!(written, ["Main 2_temp.psd", "Main_temp.psd"]);
    }

    /// M6.1305, as Encore's Edit Menu in Photoshop (docs/encore-behavior.md 9.73): the menu is edited in
    /// `<name>_temp.psd` in the project's folder for the other apps, a copy of the PSD it follows, which is never
    /// written to; each save taken in keeps the menu as it was before (`#<n>B`) and as saved (`#<n>A`, which the menu
    /// then follows), n from 1. A second save without opening it again keeps the one before from the menu's PSD.
    /// M6.1615 (9.147): as Encore's, an edit not saved keeps nothing (before, its `#1B` was written as the PSD opened),
    /// and the next save is still number 1, its `#1B` the PSD as it opened.
    #[test]
    fn a_menu_is_edited_in_a_copy_and_its_versions_are_kept() {
        use super::{EditTarget, edit_base, kept_path, next_kept};
        assert_eq!(edit_base("Main.psd"), "Main");
        assert_eq!(edit_base("Main_temp.psd"), "Main");
        assert_eq!(edit_base("Main_temp.psd#12A.psd"), "Main");
        assert_eq!(edit_base("Main 2_TEMP.PSD#1B.psd"), "Main 2");
        assert_eq!(edit_base("Intro_temp_tune.psd"), "Intro_temp_tune");
        assert_eq!(edit_base("メイン.pcraft"), "メイン");
        assert_eq!(edit_base("_temp.psd"), "menu");

        let dir = disccraft_test_support::TempDir::new("menu-psd-kept").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.session.path = Some(dir.join("Project.dcproj"));
        let made = window.run("menu.create", serde_json::json!({ "name": "Main" }));
        let menu = disccraft_project::MenuId(number(&made, "menu"));
        // The user's own PSD of the menu, which the menu follows.
        let own = dir.join("Own.psd");
        let write = |window: &crate::ui_test::Window, path: &Path| {
            let project = &window.app.session.project;
            let menu = project.menus.values().next().unwrap();
            disccraft_menu::export_menu_psd(project, menu, None, path).unwrap();
        };
        write(&window, &own);
        window.app.apply_menu_psd(menu, &own);
        let own_bytes = std::fs::read(&own).unwrap();
        let folder = window.app.craft_folder().unwrap();

        window.app.edit_menu_in_photocraft(menu);
        window.app.finish_psd_writes(&window.ctx.clone());
        let temp = folder.join("Own_temp.psd");
        assert!(temp.is_file(), "{}", window.app.status);
        assert_eq!(kept_path(&temp, 1, 'A'), folder.join("Own_temp.psd#1A.psd"));
        assert_eq!(next_kept(&temp), 1);

        // As the PSD opens: nothing kept yet. Opened again without a save: still nothing, and the number is not used.
        let open = |window: &mut crate::ui_test::Window| {
            window.app.watch(EditTarget::Menu(menu), temp.clone());
            window.app.keep_before(menu, &temp);
        };
        open(&mut window);
        assert!(!kept_path(&temp, 1, 'B').exists(), "kept before a save");
        open(&mut window);
        assert!(!kept_path(&temp, 1, 'B').exists(), "kept before a save");
        assert_eq!(next_kept(&temp), 1);
        // Then as PhotoCraft saves it and it is taken in.
        let before = std::fs::read(&temp).unwrap();
        std::fs::write(&temp, b"saved once").unwrap();
        let kept = window.app.keep_edited(menu, &temp);
        assert_eq!(kept, folder.join("Own_temp.psd#1A.psd"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"saved once");
        assert_eq!(std::fs::read(kept_path(&temp, 1, 'B')).unwrap(), before);
        assert_eq!(next_kept(&temp), 2);

        // Saved again: the one before is the PSD the menu follows.
        write(&window, &kept);
        window.app.apply_menu_psd(menu, &kept);
        assert_eq!(window.app.followed_psd(menu), Some(kept.clone()));
        std::fs::write(&temp, b"saved twice").unwrap();
        let again = window.app.keep_edited(menu, &temp);
        assert_eq!(again, folder.join("Own_temp.psd#2A.psd"));
        assert_eq!(
            std::fs::read(kept_path(&temp, 2, 'B')).unwrap(),
            std::fs::read(&kept).unwrap()
        );

        // The next edit opens a copy of what the menu follows, under the same name; the user's own PSD is as it was.
        window.app.edit_menu_in_photocraft(menu);
        window.app.finish_psd_writes(&window.ctx.clone());
        assert_eq!(std::fs::read(&temp).unwrap(), std::fs::read(&kept).unwrap());
        assert_eq!(std::fs::read(&own).unwrap(), own_bytes);
    }

    #[test]
    fn menu_names_become_file_names() {
        assert_eq!(file_name_for("メイン"), "メイン");
        assert_eq!(file_name_for("a/b:c*?"), "a_b_c__");
        assert_eq!(file_name_for("  ..  "), "menu");
        assert_eq!(file_name_for(""), "menu");
        // M6.1510: not a device's name, nor one Windows names otherwise.
        assert_eq!(file_name_for("Con"), "Con_");
        assert_eq!(file_name_for(" ..Scenes.. "), "Scenes");
        assert!(
            disccraft_project::name_units(&file_name_for(&"長".repeat(300)))
                <= disccraft_project::MOST_STEM_UNITS
        );
    }

    #[test]
    fn psd_paths_are_recognised() {
        assert!(is_psd_path(Path::new("menu.PSD")));
        assert!(is_psd_path(Path::new("menu.psb")));
        assert!(is_psd_path(Path::new("menu.PCraft")));
        assert!(!is_psd_path(Path::new("menu.png")));
    }

    #[test]
    fn each_kind_of_asset_has_its_craft_app() {
        assert_eq!(CraftApp::for_asset(AssetKind::Audio), [CraftApp::Sound]);
        assert_eq!(CraftApp::for_asset(AssetKind::Image), [CraftApp::Photo]);
        assert_eq!(
            CraftApp::for_asset(AssetKind::Video),
            [CraftApp::Film, CraftApp::Effect]
        );
        assert!(CraftApp::for_asset(AssetKind::Subtitle).is_empty());
    }

    #[test]
    fn the_effectcraft_steps_make_a_composition_and_queue_the_movie() {
        let steps = effectcraft_steps(Path::new("m.psd"), Path::new("m.mp4"), VideoStandard::Pal);
        assert_eq!(steps.len(), 6);
        assert_eq!(steps.first().map(String::as_str), Some("file.import"));
        assert!(
            steps
                .get(1)
                .is_some_and(|step| step.contains("composition"))
        );
        assert!(
            steps
                .get(3)
                .is_some_and(|step| step.contains("\"frameRate\":25"))
        );
        assert!(steps.get(5).is_some_and(|step| step.contains("m.mp4")));
    }

    #[test]
    fn filmcraft_opens_the_file_in_an_empty_project() {
        // M6.1134: whatever the file is called, it reads as a file and as no option of the app.
        for name in ["media/movie.mp4", "--run=x.mp4"] {
            let full = std::path::absolute(name).unwrap().into_os_string();
            assert!(std::path::Path::new(&full).is_absolute(), "{name}");
            let path = std::path::Path::new(name);
            let film = super::edit_args(super::CraftApp::Film, path);
            assert_eq!(film, [std::ffi::OsString::from("--empty"), full.clone()]);
            let sound = super::edit_args(super::CraftApp::Sound, path);
            assert_eq!(sound, [full]);
        }
    }

    /// Files written for another app never replace an existing one.
    #[test]
    fn unique_paths_do_not_overwrite() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let first = unique_path(&dir, "menu", "psd");
        std::fs::write(&first, b"x")?;
        let second = unique_path(&dir, "menu", "psd");
        assert_ne!(first, second);
        assert!(second.ends_with("menu 2.psd"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
