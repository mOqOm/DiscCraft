//! DiscCraft headless CLI (L6).
//!
//! Provides non-interactive access to the DiscCraft editing engine:
//! command discovery, single command execution, scripted execution, and
//! project inspection.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod bd_chapters;
mod check_disc;
mod inspect;
mod room;

use clap::{Parser, Subcommand};
use disccraft_build::{BuildOptions, OutputKind, Source};
use disccraft_engine::{Session, commands};
use disccraft_project::{Project, Severity};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// M6.500: mimalloc as the allocator. A transcode asks for pictures of megabytes many times a second; the system's
/// allocator gave each fresh pages (half a million page faults a second), on which several transcodes side by side
/// waited for one another. mimalloc reuses its own pages: five clips at once went 1.8 times as fast.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Prints a line of a command's result as [`say`] does, in a function that returns `Result<(), String>`.
macro_rules! tell {
    ($($text:tt)*) => {
        say(&format!($($text)*))?
    };
}

const MAX_SCRIPT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Parser)]
#[command(
    name = "disccraft-cli",
    version = disccraft_project::version::text(),
    about = "DiscCraft headless CLI"
)]
struct Cli {
    /// Do not keep what is learnt of media files (their length, their indexes) in DiscCraft's media cache, the folder
    /// the application keeps it in, for the next runs (also DISCCRAFT_NO_MEDIA_CACHE=1). Not --cache's transcodes
    #[arg(long, global = true)]
    no_media_cache: bool,
    #[command(subcommand)]
    command: Sub,
}

#[derive(Subcommand)]
enum Sub {
    Commands {
        #[arg(long)]
        json: bool,
    },
    Exec {
        project: PathBuf,
        command: String,
        params: Option<String>,
        /// Save over the project's file also when another program saved it after this command opened it (M6.1504:
        /// else it ends with an error and writes nothing)
        #[arg(long)]
        replace: bool,
    },
    Run {
        project: PathBuf,
        script: PathBuf,
        /// Save over the project's file also when another program saved it after the script opened it (M6.1504: else
        /// the script ends with an error and writes nothing)
        #[arg(long)]
        replace: bool,
    },
    Inspect {
        project: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Run the MCP server (JSON-RPC over stdin / stdout) for AI agents
    Mcp {
        /// Drive the running DiscCraft window instead of a project of its own: the address of its control channel
        /// (`disccraft --control <PORT>`), as 127.0.0.1:<PORT>, with the same DISCCRAFT_CONTROL_TOKEN in the environment
        #[arg(long, value_name = "127.0.0.1:PORT")]
        bridge: Option<String>,
        /// A folder the tools may read files from (required; give it again for more folders). A command that
        /// names a file elsewhere, or opens a project that refers to one, is refused
        #[arg(long = "automation-read-root", value_name = "FOLDER", required = true)]
        read_roots: Vec<PathBuf>,
        /// A folder the tools may write files to (required; give it again for more folders): saving, building,
        /// exporting
        #[arg(long = "automation-write-root", value_name = "FOLDER", required = true)]
        write_roots: Vec<PathBuf>,
    },
    Build {
        project: PathBuf,
        /// Output folder (VIDEO_TS, or a Blu-ray's BDMV, is written inside it)
        #[arg(long, required_unless_present_any = ["iso", "ddp"])]
        out: Option<PathBuf>,
        /// Write a disc image (.iso) instead of a folder
        #[arg(long)]
        iso: Option<PathBuf>,
        /// Write a DVD's DDP image for replication into this folder (MAIN.DAT, CONTROL.DAT, DDPID)
        #[arg(long, conflicts_with = "iso")]
        ddp: Option<PathBuf>,
        /// Keep transcoded media in this folder (shared between builds) instead of beside the project file
        /// (beside the output for a project not saved yet)
        #[arg(long)]
        cache: Option<PathBuf>,
        /// Language (ISO 639-1, e.g. ja) of audio without its own when the project names none; else the
        /// system's language
        #[arg(long)]
        audio_language: Option<String>,
        /// When the disc comes out larger than the project's capacity, build it again (at most twice) with lower bit
        /// rates for the video DiscCraft converts at a rate of its own, when they make it fit. The lower rates stay for
        /// the project as it is (`exec <project> disc.forgetFit` takes them back)
        #[arg(long)]
        fit: bool,
    },
    /// Make a disc image, a DDP image or a disc folder from a disc made before, without a project (M6.754, as the
    /// Build panel's Source): a disc folder (a folder holding VIDEO_TS or BDMV, that folder itself, or a drive) into
    /// an image or a DVD's DDP image, a disc image into a disc folder or a DVD's DDP image. A DVD or a Blu-ray, as the
    /// source is
    BuildFrom {
        /// The disc folder or the disc image (.iso) made before
        source: PathBuf,
        /// The disc folder to make, from a disc image (VIDEO_TS or BDMV is written inside it)
        #[arg(long, required_unless_present_any = ["iso", "ddp"])]
        out: Option<PathBuf>,
        /// The disc image to make, from a disc folder
        #[arg(long, conflicts_with = "out")]
        iso: Option<PathBuf>,
        /// The folder to make a DVD's DDP image in (MAIN.DAT, CONTROL.DAT, DDPID)
        #[arg(long, conflicts_with_all = ["iso", "out"])]
        ddp: Option<PathBuf>,
        /// The volume name of an image made from a folder (default: made from the image's file name)
        #[arg(long)]
        name: Option<String>,
    },
    /// List the disc recorders and the discs in them (M9.35). Windows only for now (M6.1797)
    Recorders,
    /// Write a disc image (a DVD or Blu-ray ISO that `build --iso` makes) to the disc in a recorder (M9.35). Windows
    /// only for now: elsewhere, write the image with other software (M6.1797)
    Burn {
        image: PathBuf,
        /// The recorder: its id or drive letter as `recorders` lists them (default: the first)
        #[arg(long)]
        recorder: Option<String>,
        /// Write speed as a multiple of 1x (default: the fastest)
        #[arg(long)]
        speed: Option<f64>,
        /// Erase (or write over) a rewritable disc with data on it
        #[arg(long)]
        erase: bool,
        /// Do not read the disc back to compare it with the image after writing (M9.38)
        #[arg(long)]
        no_verify: bool,
    },
    /// List a Blu-ray's playlists and print the chapters of the main one (M9.41): a disc in a drive (`D:`), a
    /// disc's folder, its BDMV or PLAYLIST folder, or one .mpls file. Encrypted discs are not read
    BdChapters {
        path: PathBuf,
        /// The playlist whose chapters are printed (1, 00001 or 00001.mpls; default: the longest)
        #[arg(long, conflicts_with = "all")]
        playlist: Option<String>,
        /// The chapters of every playlist that has any
        #[arg(long)]
        all: bool,
        /// Print JSON (every playlist and its chapters in seconds)
        #[arg(long, conflicts_with = "ogm")]
        json: bool,
        /// Print the chapters as an OGM chapter file (CHAPTER01=00:00:00.000 / CHAPTER01NAME=...)
        #[arg(long)]
        ogm: bool,
    },
    /// Check the structure of a built disc (M6.710): a DVD-Video or Blu-ray (HDMV) disc's folder, its VIDEO_TS or
    /// BDMV folder, a disc image (.iso) or a DDP image's folder. Lists each broken reference or bound with its file and
    /// object, and exits with 1 when there is an error. Nothing is written
    CheckDisc {
        path: PathBuf,
        /// Also read the video of a Blu-ray's stream files as a player's decoder takes it (M6.1157): its headers, the buffer
        /// it says it needs, the times, and the buffers its packets go through. Of a DVD, each sequence header of its VOBs
        /// against the video attributes of its VOBS (M6.1775). All of the disc is read
        #[arg(long)]
        streams: bool,
        /// Print JSON (what was checked, and each problem's severity, kind, file, object and message)
        #[arg(long)]
        json: bool,
        /// Of a folder that holds both a DVD-Video and a Blu-ray (each is told), the one to check: `dvd` (the default)
        /// or `bd` (M6.1532)
        #[arg(long, value_parser = ["dvd", "bd"])]
        format: Option<String>,
    },
    /// Read the disc in a recorder back and compare it with a disc image, sector by sector (M9.38). Windows only for
    /// now (M6.1797)
    Verify {
        image: PathBuf,
        /// The recorder: its id or drive letter as `recorders` lists them (default: the first)
        #[arg(long)]
        recorder: Option<String>,
    },
    /// Print what the drive tells of the disc in a recorder: its status, sessions and tracks (reserved, blank, next
    /// writable address, size) and a dual-layer disc's layers (M9.45). Nothing is written. Windows only for now
    /// (M6.1797)
    DiscInfo {
        /// The recorder: its id or drive letter as `recorders` lists them (default: the first)
        #[arg(long)]
        recorder: Option<String>,
    },
    /// Make the disc's label (M6.506, M6.507): a DesignCraft document of the disc's face, 120 mm square, to print on
    /// a printable disc. A menu's background filling the printable ring (nothing is printed on the hole or past the
    /// edge), the disc's name and its named chapters as type, and guides that do not print. An --out ending in .psd
    /// writes a PSD for PhotoCraft instead (the ring as a layer mask)
    DiscLabel {
        project: PathBuf,
        /// The document to write: .designcraft (made by DesignCraft's command line), or .psd
        #[arg(long)]
        out: PathBuf,
        /// The printable ring's inner diameter in mm, as the disc's package says (a "wide printable" disc 22,
        /// others 43): 15 to 120, at least 1 mm less than the outer one
        #[arg(long, default_value_t = 22.0)]
        inner: f32,
        /// The printable ring's outer diameter in mm (up to 120)
        #[arg(long, default_value_t = 118.0)]
        outer: f32,
        /// Pixels an inch of a PSD (150 to 600)
        #[arg(long, default_value_t = 300.0)]
        dpi: f32,
        /// The menu whose background is the picture, by its name (default: the menu the disc plays first); `none`
        /// for a white disc
        #[arg(long)]
        menu: Option<String>,
        /// The title across the upper half (default: the disc's name; none without one)
        #[arg(long)]
        title: Option<String>,
        /// Leave the chapters out
        #[arg(long)]
        no_chapters: bool,
        /// Link the label to the project and save the project (M6.509: as the application does, which opens it
        /// again with File ▸ Open Disc Label)
        #[arg(long)]
        link: bool,
    },
}

fn main() -> ExitCode {
    disccraft_platform::bound_transcodes_by_memory();
    disccraft_platform::bound_transcodes_by_room();
    // M6.1545: what a build or a check let go is given back to the system a second or two after, also while `mcp`
    // waits for the next command.
    disccraft_platform::give_back_memory_in_time();
    // M12.40: DISCCRAFT_HARDWARE_ENCODER=1 encodes HD H.264 on the system's hardware encoder (as the application's
    // Preferences ▸ Memory does), falling back to the CPU.
    if std::env::var_os("DISCCRAFT_HARDWARE_ENCODER").is_some_and(|value| value == "1") {
        disccraft_platform::use_for_transcodes(true);
    }
    // M12.53: DISCCRAFT_HARDWARE_SPEED=quality|balanced|speed weighs the hardware encoder's speed against its quality
    // (balanced when not given).
    if let Some(speed) = std::env::var("DISCCRAFT_HARDWARE_SPEED")
        .ok()
        .and_then(|id| disccraft_platform::HardwareSpeed::from_id(&id))
    {
        disccraft_platform::set_hardware_speed(speed);
    }
    // M12.52: DISCCRAFT_GPU_CONVERSION=1 scales and converts the pictures that go through RGB on the graphics card.
    if std::env::var_os("DISCCRAFT_GPU_CONVERSION").is_some_and(|value| value == "1") {
        disccraft_platform::use_gpu_conversion(true);
    }
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            use std::io::Write;
            // Like the output, a closed error stream is not a reason to panic.
            let _ = writeln!(std::io::stderr(), "error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// M6.1457: the environment variable that turns the media cache off, as `--no-media-cache` does (`1`).
const NO_MEDIA_CACHE: &str = "DISCCRAFT_NO_MEDIA_CACHE";

/// M6.1457: whether `command` keeps what it learns of media files in the application's media cache, as the application
/// does: those that open a project, and the MCP server of its own project (behind `--bridge` the window keeps its own).
/// `inspect`, which only reads a project, and the commands that say they write nothing do not use it.
fn keeps_media_facts(command: &Sub) -> bool {
    matches!(
        command,
        Sub::Exec { .. }
            | Sub::Run { .. }
            | Sub::Build { .. }
            | Sub::DiscLabel { .. }
            | Sub::Mcp { bridge: None, .. }
    )
}

/// M6.1457: keeps what is learnt of media files in the application's media cache (the folder chosen in its Preferences ▸
/// Media, else the one beside its settings, which are read and not written), as the application does, unless `off`
/// (`--no-media-cache`) or DISCCRAFT_NO_MEDIA_CACHE=1 says not to. A folder that cannot be made or written is done
/// without, without a word, as before.
fn keep_media_cache(off: bool) {
    let off_here = std::env::var_os(NO_MEDIA_CACHE).is_some_and(|value| value == "1");
    if off || off_here {
        return;
    }
    if let Some(dir) = disccraft_engine::own_folders::media_cache_folder() {
        disccraft_engine::enable_media_cache(&dir);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    if keeps_media_facts(&cli.command) {
        keep_media_cache(cli.no_media_cache);
    }
    // M6.1064: a build or a disc being written does not stand still because nobody touches the computer. (The MCP server
    // waits for its agent most of the time, and asks while a command runs, M6.1092; what only tells something is done at
    // once.)
    // M6.1350: nor is it slowed down to save power while the console is minimized or behind another window.
    let _held = matches!(
        cli.command,
        Sub::Exec { .. }
            | Sub::Run { .. }
            | Sub::Build { .. }
            | Sub::BuildFrom { .. }
            | Sub::Burn { .. }
            | Sub::Verify { .. }
            | Sub::CheckDisc { .. }
    )
    .then(|| {
        let _ = disccraft_platform::stay_awake(disccraft_platform::Awake::Working);
        disccraft_platform::at_full_speed()
    });
    match cli.command {
        Sub::Commands { json } => list_commands(json),
        Sub::Exec {
            project,
            command,
            params,
            replace,
        } => exec_command(&project, &command, params.as_deref(), replace),
        Sub::Run {
            project,
            script,
            replace,
        } => run_script(&project, &script, replace),
        Sub::Inspect { project, json } => inspect_project(&project, json),
        Sub::Mcp {
            bridge,
            read_roots,
            write_roots,
        } => {
            // M9.79: the folders the tools may use, checked before anything is served.
            let guard = disccraft_automation::PathGuard::new(&read_roots, &write_roots)
                .map_err(|e| format!("mcp: {e}"))?;
            match bridge {
                None => disccraft_automation::McpServer::new(guard)
                    .serve(std::io::stdin().lock(), std::io::stdout().lock())
                    .map_err(|e| format!("mcp: {e}")),
                Some(address) => {
                    let token = std::env::var(disccraft_automation::TOKEN_VAR).ok();
                    let bridge = disccraft_automation::Bridge::new(&address, token.as_deref())
                        .map_err(|e| format!("mcp --bridge: {e}"))?;
                    disccraft_automation::McpBridgeServer::new(bridge, guard)
                        .serve(std::io::stdin().lock(), std::io::stdout().lock())
                        .map_err(|e| format!("mcp: {e}"))
                }
            }
        }
        Sub::Build {
            project,
            out,
            iso,
            ddp,
            cache,
            audio_language,
            fit,
        } => {
            let (path, output) = match (iso, ddp, out) {
                (Some(iso), _, _) => (iso, "iso"),
                (None, Some(ddp), _) => (ddp, "ddp"),
                (None, None, Some(out)) => (out, "folder"),
                (None, None, None) => return Err("--out, --iso or --ddp is required".to_string()),
            };
            build_project(
                &project,
                &path,
                output,
                (cache.as_deref(), audio_language.as_deref(), fit),
            )
        }
        Sub::BuildFrom {
            source,
            out,
            iso,
            ddp,
            name,
        } => {
            let (path, output) = match (iso, ddp, out) {
                (Some(iso), _, _) => (iso, OutputKind::Iso),
                (None, Some(ddp), _) => (ddp, OutputKind::Ddp),
                (None, None, Some(out)) => (out, OutputKind::Folder),
                (None, None, None) => return Err("--out, --iso or --ddp is required".to_string()),
            };
            build_from(&source, &path, output, name.as_deref())
        }
        Sub::Recorders => list_recorders(),
        Sub::Burn {
            image,
            recorder,
            speed,
            erase,
            no_verify,
        } => burn_image(&image, recorder.as_deref(), speed, (erase, !no_verify)),
        Sub::CheckDisc {
            path,
            streams,
            json,
            format,
        } => check_disc::run(&path, streams, json, format.as_deref()),
        Sub::Verify { image, recorder } => verify_disc(&image, recorder.as_deref()),
        Sub::DiscInfo { recorder } => disc_info(recorder.as_deref()),
        Sub::DiscLabel {
            project,
            out,
            inner,
            outer,
            dpi,
            menu,
            title,
            no_chapters,
            link,
        } => disc_label(
            &project,
            &out,
            (inner, outer, dpi),
            (menu.as_deref(), title.as_deref()),
            (!no_chapters, link),
        ),
        Sub::BdChapters {
            path,
            playlist,
            all,
            json,
            ogm,
        } => bd_chapters::run(
            &path,
            &bd_chapters::Options {
                playlist,
                all,
                json,
                ogm,
            },
        ),
    }
}

/// M6.1797: what the disc writing commands say on a system DiscCraft writes no discs on yet (Linux and macOS): how a
/// disc is made there instead.
const NO_WRITING_HERE: &str = "writing discs is not available on this system yet: build a folder (`build --out`) or a disc image (`build --iso`), and write it to a disc with other software";

/// The recorder chosen by id or drive letter, else the first.
fn find_recorder(wanted: Option<&str>) -> Result<disccraft_platform::burn::Recorder, String> {
    use disccraft_platform::burn;
    let recorders = burn::recorders().map_err(|error| error.to_string())?;
    recorder_among(&recorders, wanted, burn::WRITES_DISCS)
}

/// The recorder of `recorders` chosen by id or drive letter, else the first; on a system that writes no discs
/// (`writes` false), [`NO_WRITING_HERE`].
fn recorder_among(
    recorders: &[disccraft_platform::burn::Recorder],
    wanted: Option<&str>,
    writes: bool,
) -> Result<disccraft_platform::burn::Recorder, String> {
    if !writes {
        return Err(NO_WRITING_HERE.to_owned());
    }
    match wanted {
        None => recorders.first(),
        Some(wanted) => recorders.iter().find(|recorder| {
            recorder.id == wanted
                || recorder.drives.iter().any(|drive| {
                    drive
                        .trim_end_matches(['\\', ':'])
                        .eq_ignore_ascii_case(wanted.trim_end_matches(['\\', ':']))
                })
        }),
    }
    .cloned()
    .ok_or_else(|| "no such recorder (see `disccraft-cli recorders`)".to_string())
}

/// Reads the disc in the recorder back and compares it with `image` (M9.38), with the progress on standard error.
fn verify_disc(image: &Path, wanted: Option<&str>) -> Result<(), String> {
    use disccraft_platform::burn;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let recorder = find_recorder(wanted)?;
    let progress: Arc<dyn Fn(f32) + Send + Sync> = Arc::new(|fraction| {
        use std::io::Write;
        // `as` saturates; the fraction is within 0..=1.
        let _ = write!(
            std::io::stderr(),
            "\rverifying {:3}%",
            (fraction * 100.0).round() as u32
        );
    });
    let result = burn::verify(
        &recorder.id,
        image,
        progress,
        Arc::new(AtomicBool::new(false)),
    );
    eprintln!();
    result.map_err(|error| error.to_string())?;
    tell!("the disc in {} is the same as the image", recorder.label());
    Ok(())
}

/// Writes the project's disc label to `out` (M6.506): the picture of the menu named `menu` (default: the one the disc
/// plays first; `none`: white), the disc's name, and its named chapters when `chapters`. With `link`, links it to
/// the project and saves the project (M6.509).
/// M6.1533: the printable ring and the resolution `disc-label` is given, as the label can be made with them: the ring's
/// diameters within the disc and past its hole ([`disccraft_menu::label::PRINTABLE_MM`]), the inner one at least 1 mm
/// less, and 150 to 600 dpi. The label crate took others in, and the command said what it was given ("at 0 dpi",
/// "printable from 130 to 100 mm", NaN) of a label made otherwise.
fn label_sizes(inner_mm: f32, outer_mm: f32, dpi: f32) -> Result<(), String> {
    use disccraft_menu::label::{DPI_RANGE, PRINTABLE_MM};
    let within = |mm: f32| mm.is_finite() && PRINTABLE_MM.contains(&mm);
    if !within(inner_mm) || !within(outer_mm) || inner_mm > outer_mm - 1.0 {
        return Err(format!(
            "--inner and --outer are the printable ring's diameters, from {} to {} mm, the inner one at least 1 mm less than the outer one (they were {inner_mm} and {outer_mm})",
            PRINTABLE_MM.start(),
            PRINTABLE_MM.end()
        ));
    }
    if !(dpi.is_finite() && DPI_RANGE.contains(&dpi)) {
        return Err(format!(
            "--dpi is from {} to {} (it was {dpi})",
            DPI_RANGE.start(),
            DPI_RANGE.end()
        ));
    }
    Ok(())
}

fn disc_label(
    project: &Path,
    out: &Path,
    (inner_mm, outer_mm, dpi): (f32, f32, f32),
    (menu, title): (Option<&str>, Option<&str>),
    (chapters, link): (bool, bool),
) -> Result<(), String> {
    use disccraft_menu::label::{self, DiscLabel, LabelNames};
    label_sizes(inner_mm, outer_mm, dpi)?;
    let mut session = Session::open(project).map_err(|error| error.to_string())?;
    let project_data = &session.project;
    let chosen = match menu.map(str::trim) {
        Some(name) if name.eq_ignore_ascii_case("none") => None,
        Some(name) => Some(
            project_data
                .menus
                .values()
                .find(|menu| menu.page_of.is_none() && menu.name.trim() == name)
                .map(|menu| menu.id)
                .ok_or_else(|| format!("the project has no menu named {name}"))?,
        ),
        None => label::first_menu(project_data),
    };
    let picture = chosen
        .and_then(|id| project_data.menu(id))
        .map(|menu| -> Result<_, String> {
            let (rgb, width, height) =
                disccraft_menu::menu_background_rgb(project_data, menu, None)
                    .map_err(|error| error.to_string())?;
            let frame = disccraft_project::frame_size(&project_data.settings);
            Ok((
                rgb,
                usize::from(width),
                usize::from(height),
                label::display_aspect(menu, frame),
            ))
        })
        .transpose()?;
    // M6.508: the title given, else the disc's own name (not the project file's).
    let title = title.map_or_else(
        || project_data.settings.name.trim().to_owned(),
        |title| title.trim().to_owned(),
    );
    let lines = if chapters {
        label::named_chapters(project_data)
    } else {
        Vec::new()
    };
    let count = lines.len();
    let made = DiscLabel {
        inner_mm,
        outer_mm,
        dpi,
        title,
        lines,
        picture,
        names: LabelNames {
            face: "Disc face".to_owned(),
            picture: "Picture".to_owned(),
            guides: "Guides (hidden, not printed)".to_owned(),
            lines: "Chapters".to_owned(),
        },
    };
    // M6.507: a DesignCraft document, or a PSD for PhotoCraft when the file named is one.
    let psd = out
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("psd"));
    if psd {
        label::export_disc_label_psd(&made, out).map_err(|error| error.to_string())?;
        tell!(
            "wrote {}: the disc 120 mm across at {dpi:.0} dpi, printable from {inner_mm} to {outer_mm} mm, {count} chapters",
            out.display()
        );
    } else {
        let cli = label::designcraft::find_cli().ok_or_else(|| {
            "DesignCraft was not found (set DISCCRAFT_DESIGNCRAFT_CLI to its designcraft-cli), or write a PSD for PhotoCraft with an --out ending in .psd".to_owned()
        })?;
        let result =
            label::designcraft::make(&made, &cli, out).map_err(|error| error.to_string())?;
        let chapters = match result.chapters_points {
            Some(points) if result.chapters_overset => {
                format!("{count} chapters at {points} pt, some left out (overset)")
            }
            Some(points) => format!("{count} chapters at {points} pt"),
            None => "no chapters".to_owned(),
        };
        tell!(
            "wrote {}: the disc 120 mm across, printable from {inner_mm} to {outer_mm} mm, {chapters}",
            out.display()
        );
    }
    if link {
        session.execute(
            "disc.setLabel",
            &serde_json::json!({ "path": out.to_string_lossy() }),
        )?;
        let saved = session.save(None)?;
        tell!("linked it to {}", saved.display());
    }
    Ok(())
}

/// Prints what the drive tells of the disc in the recorder (M9.45).
fn disc_info(wanted: Option<&str>) -> Result<(), String> {
    use disccraft_platform::burn;
    let recorder = find_recorder(wanted)?;
    let report = burn::disc_report(&recorder.id).map_err(|error| error.to_string())?;
    tell!("{}: {}", recorder.label(), report.kind.name());
    // M9.47: who made the disc, as the drive reads it (a DVD+R's or DVD+RW's).
    if let Some(id) = &report.media_id {
        tell!("media ID: {id}");
    }
    match &report.disc {
        Ok(disc) => tell!(
            "disc: {}, last session {}, {} session(s), tracks {}..{} in the last session, last possible lead-out at {}{}",
            match disc.status {
                0 => "empty",
                1 => "incomplete (appendable)",
                2 => "finalized",
                _ => "other",
            },
            match disc.last_session {
                0 => "empty",
                1 => "incomplete",
                2 => "reserved or damaged",
                _ => "complete",
            },
            disc.sessions,
            disc.first_track_in_last_session,
            disc.last_track_in_last_session,
            disc.last_possible_lead_out,
            if disc.erasable { ", erasable" } else { "" }
        ),
        Err(error) => tell!("disc: {error}"),
    }
    for track in &report.tracks {
        match track {
            Ok(track) => tell!(
                "track {} (session {}): start {}, size {}, free {}{}{}, next writable {}, last recorded {}",
                track.track,
                track.session,
                track.start,
                track.size,
                track.free_blocks,
                if track.reserved { ", reserved" } else { "" },
                if track.blank { ", blank" } else { "" },
                track
                    .next_writable
                    .map_or_else(|| "-".to_owned(), |lba| lba.to_string()),
                track
                    .last_recorded
                    .map_or_else(|| "-".to_owned(), |lba| lba.to_string()),
            ),
            Err(error) => tell!("track: {error}"),
        }
    }
    if let Some(boundary) = report.layer_boundary {
        tell!(
            "layer 0: {} sectors ({})",
            boundary.layer0_sectors,
            if boundary.fixed {
                "fixed"
            } else {
                "can be made smaller"
            }
        );
        // M9.47: an empty DVD+R DL with its layer 0 fixed had a writing stop on it.
        if boundary.fixed
            && report.kind == burn::MediaKind::DvdPlusRDualLayer
            && report.disc.as_ref().is_ok_and(|disc| disc.status == 0)
        {
            tell!(
                "a writing stopped on this disc before: the drive calls it empty, but part of it may be written"
            );
        }
    }
    if let Some(written) = report.written_layer0 {
        tell!("written layer 0 ends after {written} sectors");
    }
    // M9.159: how a rewritable disc is formatted, and the sizes that the drive could format it to.
    match &report.formats {
        None => {}
        Some(Err(error)) => tell!("format: {error}"),
        Some(Ok(told)) => {
            tell!(
                "format: {}, {} sectors",
                if told.formatted {
                    "formatted"
                } else {
                    "not formatted"
                },
                told.blocks
            );
            for format in &told.formats {
                tell!(
                    "  can be formatted to {} sectors (type {:02X}h, parameter {})",
                    format.blocks,
                    format.kind,
                    format.parameter
                );
            }
        }
    }
    Ok(())
}

/// Prints each recorder (id, drive and name) and the disc in it.
fn list_recorders() -> Result<(), String> {
    use disccraft_platform::burn;
    let recorders = burn::recorders().map_err(|error| error.to_string())?;
    if !burn::WRITES_DISCS {
        tell!("{NO_WRITING_HERE}");
    } else if recorders.is_empty() {
        tell!("no recorder found");
    }
    for recorder in &recorders {
        tell!("{}\t{}", recorder.id, recorder.label());
        match burn::media(&recorder.id) {
            Ok(None) => tell!("\tno disc"),
            Ok(Some(media)) => {
                let speeds: Vec<String> = media
                    .write_speeds
                    .iter()
                    .map(|speed| format!("{}x", media.kind.speed_factor(*speed)))
                    .collect();
                tell!(
                    "\t{}{}{}, {} of {} bytes free, speeds {}",
                    media.kind.name(),
                    if media.supported {
                        ""
                    } else {
                        " (cannot be written)"
                    },
                    if media.started_before() {
                        ", blank as the drive says, but a writing stopped on it before (cannot be written)"
                    } else if media.blank {
                        ", blank"
                    } else {
                        ""
                    },
                    media.free_bytes,
                    media.total_bytes,
                    speeds.join(" ")
                );
                // M9.42: where a dual-layer disc's first layer ends, and whether it can still be set.
                if let Some(boundary) = media.layer_boundary {
                    tell!(
                        "	layer 0: {} sectors ({})",
                        boundary.layer0_sectors,
                        if boundary.fixed {
                            "fixed"
                        } else {
                            "can be made smaller"
                        }
                    );
                }
            }
            Err(error) => tell!("\t{error}"),
        }
    }
    Ok(())
}

/// Writes `image` to the disc in the recorder chosen by id or drive letter (else the first), with the progress on
/// standard error.
fn burn_image(
    image: &Path,
    wanted: Option<&str>,
    speed: Option<f64>,
    (erase, verify): (bool, bool),
) -> Result<(), String> {
    use disccraft_platform::burn::{self, BurnRequest, BurnStep};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let recorder = find_recorder(wanted)?;
    // The speed asked for, as the nearest the disc offers.
    let speed = match speed {
        None => None,
        Some(factor) => {
            let media = burn::media(&recorder.id)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| "there is no disc in the recorder".to_string())?;
            media.write_speeds.iter().copied().min_by(|a, b| {
                let off = |speed: u32| (media.kind.speed_factor(speed) - factor).abs();
                off(*a).total_cmp(&off(*b))
            })
        }
    };
    let request = BurnRequest {
        image: image.to_path_buf(),
        recorder: recorder.id.clone(),
        speed,
        erase_rewritable: erase,
        eject: true,
        verify,
        // M9.42: a DVD-9 image's layer break, from the note the build writes beside it.
        layer_break: disccraft_build::image_layer_break(image),
    };
    let progress: Arc<dyn Fn(BurnStep, f32) + Send + Sync> = Arc::new(|step, fraction| {
        use std::io::Write;
        let what = match step {
            BurnStep::Erasing => "erasing",
            BurnStep::Formatting => "formatting",
            BurnStep::Writing => "writing",
            BurnStep::Closing => "closing",
            BurnStep::Verifying => "verifying",
        };
        // `as` saturates; the fraction is within 0..=1.
        let _ = write!(
            std::io::stderr(),
            "\r{what} {:3}%",
            (fraction * 100.0).round() as u32
        );
    });
    burn::burn(&request, progress, Arc::new(AtomicBool::new(false)))
        .map_err(|error| error.to_string())?;
    eprintln!();
    tell!(
        "written to {}{}",
        recorder.label(),
        if verify {
            "; verified: the disc is the same as the image"
        } else {
            ""
        }
    );
    Ok(())
}

fn list_commands(json: bool) -> Result<(), String> {
    let specs = commands();

    if json {
        let mut items = Vec::with_capacity(specs.len());

        for spec in specs {
            let mut map = Map::new();
            map.insert("id".to_string(), Value::String(spec.id.to_string()));
            map.insert("label".to_string(), Value::String(spec.label.to_string()));
            map.insert(
                "menu".to_string(),
                Value::Array(
                    spec.menu
                        .iter()
                        .map(|item| Value::String(item.to_string()))
                        .collect(),
                ),
            );

            let shortcut = match spec.shortcut {
                Some(shortcut) => Value::String(shortcut.to_string()),
                None => Value::Null,
            };
            map.insert("shortcut".to_string(), shortcut);
            map.insert("params".to_string(), Value::String(spec.params.to_string()));
            map.insert("journal".to_string(), Value::Bool(spec.journal));

            items.push(Value::Object(map));
        }

        print_json_pretty(&Value::Array(items))?;
    } else {
        let id_width = specs
            .iter()
            .fold(0usize, |acc, spec| acc.max(spec.id.chars().count()));
        let label_width = specs
            .iter()
            .fold(0usize, |acc, spec| acc.max(spec.label.chars().count()));

        for spec in specs {
            say(&format!(
                "{id:<id_width$}  {label:<label_width$}  {params}",
                id = spec.id,
                label = spec.label,
                params = spec.params,
                id_width = id_width,
                label_width = label_width
            ))?;
        }
    }

    Ok(())
}

fn exec_command(
    project: &Path,
    command: &str,
    params: Option<&str>,
    replace: bool,
) -> Result<(), String> {
    let params = parse_params(params)?;
    let mut session = open_session(project)?;

    let result = session.execute(command, &params)?;
    print_json_pretty(&result)?;
    save_if_dirty(&mut session, project, replace)?;

    Ok(())
}

fn run_script(project: &Path, script: &Path, replace: bool) -> Result<(), String> {
    let metadata = fs::metadata(script).map_err(|error| format!("cannot read script: {error}"))?;
    if metadata.len() > MAX_SCRIPT_BYTES {
        return Err("script larger than 16 MiB".to_string());
    }

    let content =
        fs::read_to_string(script).map_err(|error| format!("cannot read script: {error}"))?;
    let mut session = open_session(project)?;

    for (index, raw) in content.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();

        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }

        let value = serde_json::from_str::<Value>(trimmed)
            .map_err(|error| format!("line {line}: invalid JSON: {error}"))?;

        let Some(command) = value.get("command").and_then(Value::as_str) else {
            return Err(format!("line {line}: missing command"));
        };

        let params = match value.get("params") {
            Some(params) => params.clone(),
            None => Value::Null,
        };

        let result = session
            .execute(command, &params)
            .map_err(|error| format!("line {line}: {error}"))?;

        let text = serde_json::to_string(&result)
            .map_err(|error| format!("line {line}: serialization failed: {error}"))?;
        say(&text)?;
    }

    save_if_dirty(&mut session, project, replace)?;
    Ok(())
}

fn inspect_project(project: &Path, json: bool) -> Result<(), String> {
    let mut session = Session::open(project).map_err(|error| error.to_string())?;

    if json {
        let result = session.execute("project.inspect", &Value::Null)?;
        print_json_pretty(&result)?;
    } else {
        let summary = inspect::human_summary(&session.project)?;
        say(&summary)?;
    }

    Ok(())
}

fn build_project(
    project: &Path,
    out: &Path,
    output: &str,
    (cache, audio_language, fit): (Option<&Path>, Option<&str>, bool),
) -> Result<(), String> {
    if !project.exists() {
        return Err(format!(
            "project file does not exist: {}",
            project.display()
        ));
    }

    let mut session = Session::open(project)?;
    // M6.1066: told before hours of work, not after them.
    for warning in warnings_before_build(
        &session,
        (output, out),
        cache,
        disccraft_platform::disk_room::free_bytes,
    ) {
        use std::io::Write;
        // A closed error stream is not a reason to panic.
        let _ = writeln!(std::io::stderr(), "{warning}");
    }
    let mut params = Map::new();
    params.insert("output".to_string(), Value::String(output.to_string()));
    params.insert(
        "path".to_string(),
        Value::String(out.to_string_lossy().into_owned()),
    );
    if let Some(cache) = cache {
        params.insert(
            "cache".to_string(),
            Value::String(cache.to_string_lossy().into_owned()),
        );
    }
    if let Some(language) = audio_language {
        params.insert(
            "audioLanguage".to_string(),
            Value::String(language.to_string()),
        );
    }
    if fit {
        params.insert("fit".to_string(), Value::Bool(true));
    }

    let result = session
        .execute("build.start", &Value::Object(params))
        .map_err(|error| {
            // M6.1633: a DVD image larger than two layers is not made; lower rates may make it fit, as they may a disc
            // that came out larger than the one chosen.
            match disccraft_build::fit_after(&error) {
                Some(found) if !fit => format!(
                    "{error}\nnote: building again with --fit lowers the bit rate DiscCraft chose for the video from {} \
                     to {} kbit/s, so that the disc fits",
                    found.bitrate_before / 1000,
                    found.bitrate_after / 1000
                ),
                _ => error,
            }
        })?;
    print_build_summary(&result)
}

/// What [`build_project`] tells before the build of `session`'s project to the `output` (its kind and its path): that there
/// is not room for it (`free`, the room of a folder), that a disc of the other kind made before is in the folder, what will
/// not move smoothly in the Blu-ray format that was chosen (M6.1149) and what is wrong with the disc but does not stop its
/// build (M6.1375: a link that leads to nothing; the window asks whether to go on).
///
/// M6.1539: they look at the files once (M6.1431's look, as the window's estimate and check have it): what the build
/// leaves off the disc is found once for the three, and each file is asked about once. They each found it again: of 1,000
/// H.264 files on a Blu-ray, 11 of the 19 seconds before a build with nothing to transcode began to write. The look ends
/// here, before the build, which writes files.
///
/// M6.1753: and the project's files they opened are let go of then. The build's conversions read each file with a reader
/// of their own, and those stayed open to the end of the build, unread: since M6.1713 (the room a build needs counts the
/// clips a Blu-ray encodes by the streams they are encoded into, which opens their files), a short HD Blu-ray's build of
/// two 1080p H.264 files and a 1080i transport stream had 0.16 GB more at its peak than alpha.31's, through every step of
/// it. A file asked for again is opened again (what was learnt of it stays in the media cache).
fn warnings_before_build(
    session: &Session,
    output: (&str, &Path),
    cache: Option<&Path>,
    free: fn(&Path) -> Option<u64>,
) -> Vec<String> {
    let look = disccraft_engine::OneLook::new();
    let mut warnings = Vec::new();
    warnings.extend(room::warning(session, output, cache, free));
    // M6.1532: and a disc of the other kind made before in the same folder, which the build leaves as it is.
    warnings.extend(room::other_disc_warning(
        session.project.settings.kind,
        output,
    ));
    let goes_on = disccraft_build::certain_stops(&session.project).is_empty();
    let problems = disccraft_check::check_project(&session.project).into_iter();
    warnings.extend(
        problems
            .filter(|problem| {
                problem.code == "picturesLeftOut"
                    || (goes_on && problem.severity == Severity::Error)
            })
            .map(|problem| format!("warning: {}", problem.message)),
    );
    drop(look);
    for asset in session.project.assets.values() {
        disccraft_transcode::close_media(&asset.media_file());
    }
    warnings
}

/// `build-from` (M6.754): the output made from the disc made before at `source` (a folder or an image), as the
/// Build panel's Source makes it.
fn build_from(
    source: &Path,
    path: &Path,
    output: OutputKind,
    name: Option<&str>,
) -> Result<(), String> {
    let source = if source.is_dir() {
        Source::Folder(source.to_path_buf())
    } else if source.is_file() {
        Source::Image(source.to_path_buf())
    } else {
        return Err(format!("{}: there is nothing there", source.display()));
    };
    let mut project = Project::default();
    // No name: an image is named after its file.
    project.settings.name = name.unwrap_or_default().to_owned();
    let options = BuildOptions {
        output,
        path: path.to_path_buf(),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    let report = disccraft_build::build_from_source(&project, &source, &options, &mut |_, _| {})?;
    // M6.1532: a folder made from an image beside a disc of the other kind made before, which stays as it is (the kind
    // of the image is known once it is read).
    if let Some(warning) = room::other_disc_line(path, &report.other_discs) {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{warning}");
    }
    // In MiB, as `build` says it.
    let tenths = (report.total_bytes.saturating_mul(10) + (1 << 19)) >> 20;
    say(&format!("Wrote: {}", report.output.display()))?;
    if let Some(found) = &report.layer_break {
        say(&format!(
            "Layer break: sector {} of {}",
            found.sector, found.total_sectors
        ))?;
    }
    say(&format!(
        "{}.{} MiB / {:.1} s",
        tenths / 10,
        tenths % 10,
        report.seconds
    ))
}

fn print_build_summary(result: &Value) -> Result<(), String> {
    let output = result
        .get("output")
        .and_then(Value::as_str)
        .ok_or_else(|| "build result missing output".to_string())?;
    let titles = result
        .get("titles")
        .and_then(Value::as_u64)
        .ok_or_else(|| "build result missing titles".to_string())?;
    let chapters = result
        .get("chapters")
        .and_then(Value::as_u64)
        .ok_or_else(|| "build result missing chapters".to_string())?;
    let total_bytes = result
        .get("totalBytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| "build result missing totalBytes".to_string())?;
    let seconds = result
        .get("seconds")
        .and_then(Value::as_f64)
        .ok_or_else(|| "build result missing seconds".to_string())?;

    // In MiB (M6.494: 1 MiB = 1,048,576 bytes; it was millions of bytes, named MB).
    let tenths = (total_bytes.saturating_mul(10) + (1 << 19)) >> 20;

    // M6.1143: what nothing leads to and would have stopped the build.
    let left_off = result.get("leftOff").and_then(Value::as_array);
    for item in left_off.into_iter().flatten() {
        let of = |key| item.get(key).and_then(Value::as_str).unwrap_or_default();
        eprintln!(
            "warning: the {} \"{}\" is left off the disc: nothing leads to it, and it would stop the build",
            of("kind"),
            of("name")
        );
    }
    // M6.1398: and what the build found as it made the titles' video: a clip DiscCraft converted at a bit rate of its own
    // that a player may not have in time. (The check's errors it was built with were told before it.) M6.1569: and that the
    // disc came out larger than the one chosen. M6.1679: and a clip's video kept over its bit rate for want of room.
    let problems = result.get("problems").and_then(Value::as_array).into_iter();
    let found = problems.flatten().filter(|problem| {
        let code = problem.get("code").and_then(Value::as_str);
        code == Some("timelineBitrateTooHigh")
            || code == Some(disccraft_build::DISC_TOO_LARGE)
            || code == Some(disccraft_build::VIDEO_KEPT_OVER)
    });
    for message in found.filter_map(|problem| problem.get("message")?.as_str()) {
        eprintln!("warning: {message}");
    }
    // M6.1616: lower rates that would make it fit, and the rates lowered so that it fits.
    if let Some(fit) = result.get("fit").filter(|fit| !fit.is_null()) {
        let of = |key| fit.get(key).and_then(Value::as_u64).unwrap_or_default();
        eprintln!(
            "note: building again with --fit lowers the bit rate DiscCraft chose for the video from {} to {} kbit/s, so \
             that the disc fits",
            of("bitrateBefore") / 1000,
            of("bitrateAfter") / 1000
        );
    }
    let fitted = result
        .get("fittedBytes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if fitted > 0 {
        let rebuilt = result.get("rebuilt").and_then(Value::as_u64).unwrap_or(0);
        eprintln!(
            "note: the bit rate DiscCraft chose for the video is lowered to take {} MiB off the disc, as a build came out \
             larger than the disc{}; `exec <project> disc.forgetFit` takes it back",
            (fitted + (1 << 19)) >> 20,
            match rebuilt {
                0 => "",
                1 => " (built again once)",
                _ => " (built again twice)",
            }
        );
    }
    say(&format!("Wrote: {output}"))?;
    say(&format!(
        "{titles} titles / {chapters} chapters / {}.{} MiB / {seconds:.1} s",
        tenths / 10,
        tenths % 10
    ))
}

fn open_session(project: &Path) -> Result<Session, String> {
    if project.exists() {
        Session::open(project).map_err(|error| error.to_string())
    } else {
        let mut session = Session::new();
        session.path = Some(project.to_path_buf());
        Ok(session)
    }
}

/// Saves what the commands changed: in the project's own file (the one the last `file.open` or `file.saveAs` went to,
/// M6.965: it was written over the first one), or for a project without one (`file.new`) in `project`, the file on the
/// command line.
///
/// M6.1504: not over another program's save of the project's file after it was opened here (another `run`, the window),
/// unless `replace`: the error says what to do (two runs on one project both ended well, and the last one's changes
/// replaced the other's without a word).
fn save_if_dirty(session: &mut Session, project: &Path, replace: bool) -> Result<(), String> {
    if session.dirty {
        let target = session
            .path
            .clone()
            .unwrap_or_else(|| project.to_path_buf());
        if replace {
            session.take_file_as_it_is();
        }
        if let Some(change) = session.outside_change(&target) {
            return Err(format!(
                "{}: {} ({} bytes then, {} now), so the changes were not written: run again (it opens the file as it \
                 is now), or give --replace to put them over the other program's",
                change.path.display(),
                disccraft_engine::SAVED_OUTSIDE,
                change.was,
                change.now
            ));
        }
        session
            .save(Some(&target))
            .map_err(|error| error.to_string())?;
    }
    for file in session.left_behind() {
        use std::io::Write;
        // A closed error stream is not a reason to panic.
        let _ = writeln!(
            std::io::stderr(),
            "warning: {} could not be put beside the project; the project uses it in the temporary folder",
            file.display()
        );
    }
    Ok(())
}

fn parse_params(params: Option<&str>) -> Result<Value, String> {
    match params {
        Some(text) => {
            serde_json::from_str(text).map_err(|error| format!("invalid params JSON: {error}"))
        }
        None => Ok(Value::Object(Map::new())),
    }
}

fn print_json_pretty(value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    say(&text)
}

/// Writes one line to standard output. When the reader has gone (`disccraft-cli commands | head`), the rest of the
/// output is dropped and the command carries on (a script still runs and saves); `println!` would panic there.
fn say(text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}").and_then(|()| out.flush()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            Err(format!("cannot write the output: {error}"))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod warning_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use disccraft_engine::Session;
    use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
    use disccraft_mpeg2venc::{Frame420, Standard};

    /// A short MPEG-2 clip (12 frames of 720 x 480).
    fn clip_stream() -> Vec<u8> {
        let frame = Frame420 {
            width: 720,
            height: 480,
            y: vec![90; 720 * 480],
            cb: vec![120; 360 * 240],
            cr: vec![140; 360 * 240],
        };
        let mut encoder = Encoder::new(EncoderConfig {
            standard: Standard::Ntsc,
            gop_size: 6,
            bitrate: 4_000_000,
            max_bitrate: 8_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })
        .unwrap();
        let mut stream: Vec<u8> = (0..12)
            .flat_map(|_| encoder.encode_frame(&frame).unwrap())
            .collect();
        stream.extend(encoder.finish());
        stream
    }

    /// M6.1539: the warnings before a build look at the files once: of 40 short MPEG-2 files, each on a timeline of its
    /// own that nothing leads to, the system is asked about each once on this thread (the space the build needs, what
    /// the build leaves off the disc and what is wrong with it each asked again of every file).
    #[test]
    fn the_warnings_before_a_build_ask_of_each_file_once() {
        let stream = clip_stream();
        let dir = disccraft_test_support::TempDir::new("cli-warnings-look").unwrap();
        let mut session = Session::new();
        let files = 40;
        for n in 0..files {
            let file = dir.join(format!("clip{n:02}.m2v"));
            std::fs::write(&file, &stream).unwrap();
            let video = session.project.add_asset(&file).unwrap();
            let _ = session.project.add_timeline(video, None).unwrap();
        }
        let out = dir.join("disc");
        let stats = disccraft_transcode::file_stats();
        let warnings =
            super::warnings_before_build(&session, ("folder", &out), None, |_| Some(u64::MAX));
        let asked = disccraft_transcode::file_stats() - stats;
        assert!(
            asked <= files,
            "asked {asked} times of {files} files: {warnings:?}"
        );
    }

    /// M6.1753: the warnings before the build of an HD Blu-ray leave none of the project's files open. The room the build
    /// needs named the stream that each clip it encodes goes into (M6.1713), which opened the clip's file, and that stayed
    /// open, unread, to the end of the build (0.16 GB at the peak of a short HD Blu-ray's build).
    #[test]
    fn the_warnings_before_a_build_leave_the_files_closed() {
        let dir = disccraft_test_support::TempDir::new("cli-warnings-closed").unwrap();
        let file = dir.join("clip.m2v");
        std::fs::write(&file, clip_stream()).unwrap();
        let mut session = Session::new();
        let new = serde_json::json!({"kind": "bluRay", "standard": "ntsc"});
        session.execute("file.new", &new).unwrap();
        let video = serde_json::json!({"video": "1080i59.94"});
        session.execute("disc.setBlurayVideo", &video).unwrap();
        let video = session.project.add_asset(&file).unwrap();
        let _ = session.project.add_timeline(video, None).unwrap();
        let out = dir.join("disc");
        let before = disccraft_transcode::media_open(&file);
        let warnings =
            super::warnings_before_build(&session, ("folder", &out), None, |_| Some(u64::MAX));
        let after = disccraft_transcode::media_open(&file);
        assert_eq!((before, after), (false, false), "{warnings:?}");
    }
}

#[cfg(test)]
mod recorder_tests {
    #![allow(clippy::unwrap_used)]

    use super::{NO_WRITING_HERE, recorder_among};
    use disccraft_platform::burn::Recorder;

    /// M6.1797: on a system that writes no discs (Linux and macOS for now) `burn`, `verify` and `disc-info` say how a
    /// disc is made there instead of "no such recorder"; where discs are written, they choose as before.
    #[test]
    fn a_system_that_writes_no_discs_says_how_to_make_one() {
        assert_eq!(
            recorder_among(&[], None, false),
            Err(NO_WRITING_HERE.to_owned())
        );
        assert_eq!(
            recorder_among(&[], Some("E:"), false),
            Err(NO_WRITING_HERE.to_owned())
        );
        assert!(NO_WRITING_HERE.contains("build --out") && NO_WRITING_HERE.contains("build --iso"));
        let recorders = [
            Recorder {
                id: "one".to_owned(),
                name: "FIRST".to_owned(),
                drives: vec!["D:\\".to_owned()],
            },
            Recorder {
                id: "two".to_owned(),
                name: "SECOND".to_owned(),
                drives: vec!["E:\\".to_owned()],
            },
        ];
        assert_eq!(recorder_among(&recorders, None, true).unwrap().id, "one");
        assert_eq!(
            recorder_among(&recorders, Some("e:"), true).unwrap().id,
            "two"
        );
        assert_eq!(
            recorder_among(&recorders, Some("two"), true).unwrap().id,
            "two"
        );
        assert_eq!(
            recorder_among(&recorders, Some("F:"), true),
            Err("no such recorder (see `disccraft-cli recorders`)".to_owned())
        );
        assert_eq!(
            recorder_among(&[], None, true),
            Err("no such recorder (see `disccraft-cli recorders`)".to_owned())
        );
    }
}

#[cfg(test)]
mod label_tests {
    use super::label_sizes;

    /// M6.1533: `disc-label` refuses a printable ring and a resolution the label is not made with, and says what it
    /// takes; the packages' rings (22 or 43 to 118 mm) and 150 to 600 dpi are taken.
    #[test]
    fn a_label_of_sizes_it_is_not_made_with_is_refused() {
        for (inner, outer, dpi) in [
            (22.0, 118.0, 300.0),
            (43.0, 118.0, 600.0),
            (15.0, 120.0, 150.0),
            (59.0, 60.0, 300.0),
        ] {
            assert_eq!(
                label_sizes(inner, outer, dpi),
                Ok(()),
                "{inner} {outer} {dpi}"
            );
        }
        for (inner, outer) in [
            (130.0, 100.0),
            (22.0, 200.0),
            (10.0, 118.0),
            (60.0, 60.5),
            (f32::NAN, 118.0),
            (22.0, f32::INFINITY),
        ] {
            let said = label_sizes(inner, outer, 300.0).unwrap_err();
            assert!(
                said.starts_with(
                    "--inner and --outer are the printable ring's diameters, from 15 to 120 mm"
                ),
                "{said}"
            );
        }
        for dpi in [0.0, 149.0, 601.0, f32::NAN, -300.0] {
            let said = label_sizes(22.0, 118.0, dpi).unwrap_err();
            assert!(
                said.starts_with("--dpi is from 150 to 600 (it was "),
                "{said}"
            );
        }
    }
}
