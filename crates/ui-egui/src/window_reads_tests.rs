//! M6.1723: what the window's own thread reads of a project's media files while it is used. Three ways the window waited
//! while its thread read a large file through were found by reading the code (the Matroska file whose pictures M6.1700
//! counts, the `.m2v` file of M6.1712, a Matroska file without the media cache); here they are looked for by measuring. A
//! project with one file of each kind DiscCraft takes (DVD, SD and HD Blu-ray Disc), none of them read before (no media
//! cache, files new to the process), is used as on screen: its files imported, chosen, made into timelines, their clips
//! moved and trimmed, chapters put on them, the Monitor and the Project Preview started and moved on, the project checked,
//! its usage worked out, a menu's background set, a transcode reverted, a file replaced, the project saved, edits undone
//! and the project opened again, with a media cache new to the files, as the app has one (each test in a program of its
//! own: the cache is the process's). What transcode's readers read of each file on the window's thread is counted for each
//! pass and each gesture ([`disccraft_transcode::reads_here_for_tests`]): one that reads more than half of a file (past
//! [`THROUGH_FROM`]) fails, unless it is one of those known and left for later ([`STILL_READ`]) or a head of a larger file
//! ([`HEAD_MOST`]).
//!
//! `DISCCRAFT_WINDOW_READS=find` (a finding run, by hand, one test at a time with `--test-threads=1`): the files are made
//! at two lengths, the second four times as large, without a media cache, with one new to them and with one that knows
//! them ([`Case`]), and each step also says what the process read by the system's count
//! (which takes in what is read without transcode's readers, and on other threads too), the processor time of the window's
//! thread and the time on the wall, with the calls of the window's thread when a pass took long
//! ([`disccraft_platform::crash::other_threads`]; `cargo xtask symbolicate` names them). ffmpeg makes the videos and the
//! sound (skipped without it).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::app::Selection;
use crate::ui_test::Window;
use crate::workspace::Panel;
use disccraft_project::{AssetId, TimelineId};
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg, fixtures, make_fixture};
use disccraft_transcode::ReadsHere;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// From how many bytes the window's thread reading more than half of a file in one pass (or one gesture) is reading it
/// through (or again and again): a subtitle file or a small picture is read whole.
const THROUGH_FROM: u64 = 1 << 20;

/// How much of a file's head DiscCraft reads at the most to look at it (16 MiB), with a few small reads beside: so much of a
/// larger file in a pass is a head looked at, which does not grow with the file, not a read through (that the window's
/// thread looks at the heads of files at all is left for later: docs/backlog.md, 1).
const HEAD_MOST: u64 = 17 << 20;

/// The videos whose timelines the gate's run edits, and whose menu backgrounds it sets (the finding run's, all of them):
/// the first is the timeline with the sound and the subtitles.
const EDITED: [Kind; 3] = [Kind::M2v, Kind::Ts, Kind::Mkv];

/// The videos whose timelines' Project Preview the gate's run begins (the finding run's, all of them).
const PREVIEWED: [Kind; 4] = [Kind::M2v, Kind::Ts, Kind::Mp4, Kind::Mkv];

/// What the window's thread is known still to read through, left for later (docs/backlog.md, 1): the steps (their name, or
/// the name before what follows: `"revert"` is every `revert …` step), the kinds of file read through, how many times its
/// size a pass reads of one at the most (as it was measured, with room), and why. A file read through in a pass that is not
/// here fails the gate's run.
const STILL_READ: [(&str, &[Kind], u64, &str); 2] = [
    (
        "preview",
        &PREVIEWED,
        4,
        "the Project Preview of a title that is made again looks at the heads of its files (16 MB each)",
    ),
    (
        "revert",
        &[Kind::Mpg, Kind::Ts, Kind::M2ts],
        2,
        "Revert to Original looks at the head of a program or transport stream file (16 MB)",
    ),
];

/// Whether [`STILL_READ`] has the file `path` (of `size` bytes) read through in the step `step`, `bytes` of it in a pass.
fn still_read(step: &str, path: &Path, bytes: u64, size: u64) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let Some(kind) = KINDS.into_iter().find(|kind| kind.extension() == extension) else {
        return false;
    };
    STILL_READ.iter().any(|(name, kinds, times, _)| {
        kinds.contains(&kind)
            && (step == *name || step.starts_with(&format!("{name} ")))
            && bytes <= size.saturating_mul(*times)
    })
}

/// The project's timelines count time in these.
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// A kind of file DiscCraft takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    M2v,
    Mpg,
    Ts,
    M2ts,
    Mp4,
    Mov,
    Mkv,
    Avi,
    Wav,
    Ac3,
    Mp3,
    Flac,
    Psd,
    Still,
    Srt,
    Sup,
}

const KINDS: [Kind; 16] = [
    Kind::M2v,
    Kind::Mpg,
    Kind::Ts,
    Kind::M2ts,
    Kind::Mp4,
    Kind::Mov,
    Kind::Mkv,
    Kind::Avi,
    Kind::Wav,
    Kind::Ac3,
    Kind::Mp3,
    Kind::Flac,
    Kind::Psd,
    Kind::Still,
    Kind::Srt,
    Kind::Sup,
];

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::M2v => "m2v",
            Self::Mpg => "mpg",
            Self::Ts => "ts",
            Self::M2ts => "m2ts",
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Mkv => "mkv",
            Self::Avi => "avi",
            Self::Wav => "wav",
            Self::Ac3 => "ac3",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Psd => "psd",
            Self::Still => "png",
            Self::Srt => "srt",
            Self::Sup => "sup",
        }
    }

    fn is_video(self) -> bool {
        matches!(
            self,
            Self::M2v
                | Self::Mpg
                | Self::Ts
                | Self::M2ts
                | Self::Mp4
                | Self::Mov
                | Self::Mkv
                | Self::Avi
        )
    }

    fn is_sound(self) -> bool {
        matches!(self, Self::Wav | Self::Ac3 | Self::Mp3 | Self::Flac)
    }
}

/// How large the files are made: seconds of video and sound, and how many times as wide and high the pictures.
#[derive(Clone, Copy, Debug)]
struct Size {
    seconds: u32,
    scale: u32,
}

/// The files of the test: four times as large in the finding run's second ([`Size::LARGER`]).
impl Size {
    const SMALL: Self = Self {
        seconds: 3,
        scale: 1,
    };
    const LARGER: Self = Self {
        seconds: 12,
        scale: 2,
    };
}

/// Whether this is a finding run (`DISCCRAFT_WINDOW_READS=find`).
fn finding() -> bool {
    std::env::var("DISCCRAFT_WINDOW_READS").is_ok_and(|value| value == "find")
}

/// What ffmpeg is given to make a file of `kind` of `size` (after its input options), its pictures noisy enough that
/// the video takes about the bit rate it is given.
fn ffmpeg_args(kind: Kind, size: Size) -> Vec<String> {
    let seconds = size.seconds;
    let picture = |width: u32, height: u32, rate: &str| {
        [
            "-f".to_owned(),
            "lavfi".to_owned(),
            "-i".to_owned(),
            format!(
                "testsrc2=s={width}x{height}:r={rate}:d={seconds},noise=alls=12:allf=t,format=yuv420p{}",
                if kind == Kind::Ts {
                    ",setfield=tff"
                } else {
                    ""
                }
            ),
        ]
    };
    let tone = [
        "-f".to_owned(),
        "lavfi".to_owned(),
        "-i".to_owned(),
        format!("sine=frequency=440:sample_rate=48000:d={seconds}"),
    ];
    let hiss = [
        "-f".to_owned(),
        "lavfi".to_owned(),
        "-i".to_owned(),
        format!("anoisesrc=d={seconds}:c=pink:r=48000:a=0.3"),
    ];
    let sd_mpeg2 = "-c:v mpeg2video -b:v 8M -maxrate 9M -bufsize 1835k -g 15 -bf 2 -aspect 4:3";
    let blu_ray_h264 = "-c:v libx264 -preset ultrafast -profile:v high -level 4.1 -b:v 20M -g 24 -bf 2 \
        -x264-params bluray-compat=1:slices=4:aud=1:vbv-maxrate=30000:vbv-bufsize=30000:open-gop=0:scenecut=0";
    let words = |text: &str| {
        text.split(' ')
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let mut args: Vec<String> = Vec::new();
    match kind {
        Kind::M2v => {
            args.extend(picture(720, 480, "30000/1001"));
            args.extend(words(sd_mpeg2));
            args.extend(words("-f mpeg2video"));
        }
        Kind::Mpg => {
            args.extend(picture(720, 480, "30000/1001"));
            args.extend(tone);
            args.extend(words(sd_mpeg2));
            args.extend(words("-c:a ac3 -b:a 448k -ac 2 -f dvd"));
        }
        Kind::Ts => {
            args.extend(picture(1920, 1080, "30000/1001"));
            args.extend(tone);
            args.extend(words(
                "-c:v mpeg2video -b:v 20M -maxrate 25M -bufsize 9781k -g 15 -bf 2 -flags +ilme+ildct -aspect 16:9",
            ));
            args.extend(words("-c:a ac3 -b:a 448k -ac 2 -f mpegts"));
        }
        Kind::M2ts => {
            args.extend(picture(1920, 1080, "24000/1001"));
            args.extend(tone);
            args.extend(words(blu_ray_h264));
            args.extend(words(
                "-c:a ac3 -b:a 448k -ac 2 -f mpegts -mpegts_m2ts_mode 1",
            ));
        }
        Kind::Mp4 => {
            args.extend(picture(1280, 720, "30000/1001"));
            args.extend(tone);
            args.extend(words(
                "-c:v libx264 -preset ultrafast -b:v 12M -c:a aac -b:a 192k -f mp4",
            ));
        }
        Kind::Mov => {
            args.extend(picture(1920, 1080, "30000/1001"));
            args.extend(tone);
            args.extend(words(
                "-c:v libx264 -preset ultrafast -b:v 16M -c:a pcm_s16le -f mov",
            ));
        }
        Kind::Mkv => {
            args.extend(picture(1920, 1080, "24000/1001"));
            args.extend(tone);
            args.extend(words(blu_ray_h264));
            args.extend(words("-c:a ac3 -b:a 448k -ac 2 -f matroska"));
        }
        Kind::Avi => {
            args.extend(picture(640, 480, "30000/1001"));
            args.extend(tone);
            args.extend(words(
                "-c:v mjpeg -q:v 3 -pix_fmt yuvj420p -c:a pcm_s16le -f avi",
            ));
        }
        Kind::Wav => {
            args.extend(tone);
            args.extend(words("-ac 2 -c:a pcm_s16le -f wav"));
        }
        Kind::Ac3 => {
            args.extend(tone);
            args.extend(words("-ac 2 -c:a ac3 -b:a 448k -f ac3"));
        }
        Kind::Mp3 => {
            args.extend(tone);
            args.extend(words("-ac 2 -c:a libmp3lame -b:a 320k -f mp3"));
        }
        Kind::Flac => {
            args.extend(hiss);
            args.extend(words("-ac 2 -c:a flac -sample_fmt s32 -f flac"));
        }
        Kind::Still => {
            let (width, height) = (1920 * size.scale, 1080 * size.scale);
            args.extend(words("-f lavfi -i"));
            args.push(format!(
                "testsrc2=s={width}x{height}:d=1,noise=alls=60:allf=t"
            ));
            args.extend(words("-frames:v 1 -c:v png -f image2"));
        }
        Kind::Psd | Kind::Srt | Kind::Sup => {}
    }
    args
}

/// A file of `kind` of `size` among the fixtures (made once): `None` when it could not be made.
fn material(ffmpeg: &Path, kind: Kind, size: Size) -> Option<PathBuf> {
    let path = fixtures().join(format!(
        "m1723-{}-{}.{}",
        size.seconds,
        size.scale,
        kind.extension()
    ));
    let made = make_fixture(&path, |part| match kind {
        Kind::Psd => psd(part, size),
        Kind::Srt => std::fs::write(part, srt(size)).is_ok(),
        Kind::Sup => std::fs::write(part, sup(size)).is_ok(),
        _ => Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-threads", "4"])
            .args(ffmpeg_args(kind, size))
            .arg(part)
            .status()
            .is_ok_and(|status| status.success()),
    });
    made.is_ok().then_some(path)
}

/// A PSD of two layers (noise under a button's box), 1280 x 720 pixels times the scale of `size`, at `path`.
fn psd(path: &Path, size: Size) -> bool {
    use disccraft_photo::PsdLayer;
    let (width, height) = (1280 * size.scale, 720 * size.scale);
    let pixels = (width * height) as usize;
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut noise = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let [r, g, b, ..] = seed.to_le_bytes();
        noise.extend([r, g, b, 255]);
    }
    let mut button = vec![0_u8; pixels * 4];
    for y in height / 3..height / 2 {
        for x in width / 3..width * 2 / 3 {
            let at = ((y * width + x) * 4) as usize;
            button[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
        name: name.to_owned(),
        rgba,
        visible: true,
    };
    disccraft_photo::write_layered_psd(
        path,
        width,
        height,
        &[raster("Background", noise), raster("Button", button)],
    )
    .is_ok()
}

/// Subtitles of words, four a second, for the seconds of `size`.
fn srt(size: Size) -> String {
    let mut text = String::new();
    let time = |ms: u32| {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    for at in 0..size.seconds * 4 {
        let _ = write!(
            text,
            "{}\n{} --> {}\nThe words of line {at}\n\n",
            at + 1,
            time(at * 250),
            time(at * 250 + 200)
        );
    }
    text
}

/// A `.sup` of two pictures a second (480 x 90 white pixels at (720, 900) of 1920 x 1080, a quarter second each) for the
/// seconds of `size`.
fn sup(size: Size) -> Vec<u8> {
    let mut file = Vec::new();
    let mut segment = |at: u32, kind: u8, body: &[u8]| {
        file.extend_from_slice(b"PG");
        file.extend_from_slice(&at.to_be_bytes());
        file.extend_from_slice(&[0, 0, 0, 0, kind]);
        file.extend_from_slice(&u16::try_from(body.len()).unwrap().to_be_bytes());
        file.extend_from_slice(body);
    };
    let video = [7, 128, 4, 56, 0x10];
    for picture in 0..size.seconds * 2 {
        let (start, end) = (picture * 45_000, picture * 45_000 + 22_500);
        let number = u16::try_from(picture * 2).unwrap().to_be_bytes();
        // An epoch start with one object of palette 0 at its place.
        let shows = [&number[..], &[0x80, 0, 0, 1, 0, 0, 0, 0, 2, 208, 3, 132]].concat();
        segment(start, 0x16, &[&video[..], &shows].concat());
        segment(start, 0x14, &[0, 0, 1, 235, 128, 128, 255]);
        // 90 lines, each a run of 480 pixels of colour 1.
        let lines = [0, 0xC1, 0xE0, 1, 0, 0].repeat(90);
        let object = [0, 0, 0, 0xC0, 0, 2, 32, 1, 224, 0, 90];
        segment(start, 0x15, &[&object[..], &lines].concat());
        segment(start, 0x80, &[]);
        let number = u16::try_from(picture * 2 + 1).unwrap().to_be_bytes();
        segment(
            end,
            0x16,
            &[&video[..], &number[..], &[0, 0, 0, 0]].concat(),
        );
        segment(end, 0x80, &[]);
    }
    file
}

/// The disc a project is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disc {
    Dvd,
    SdBluRay,
    HdBluRay,
}

impl Disc {
    fn name(self) -> &'static str {
        match self {
            Self::Dvd => "DVD",
            Self::SdBluRay => "SD Blu-ray",
            Self::HdBluRay => "HD Blu-ray",
        }
    }
}

/// What one pass or one gesture took on the window's thread.
#[derive(Clone, Copy, Debug, Default)]
struct Took {
    /// What transcode's readers read on it.
    counted: ReadsHere,
    /// What the process read meanwhile, by the system's count (on every thread).
    system: u64,
    /// The window's thread's processor time.
    cpu: Duration,
    wall: Duration,
}

impl Took {
    fn add(&mut self, other: Self) {
        self.counted.bytes += other.counted.bytes;
        self.counted.opens += other.counted.opens;
        self.counted.waited += other.counted.waited;
        self.system += other.system;
        self.cpu += other.cpu;
        self.wall += other.wall;
    }
}

/// What the meters say now.
#[derive(Clone, Copy)]
struct Meters {
    counted: ReadsHere,
    system: u64,
    cpu: Duration,
    at: Instant,
}

impl Meters {
    fn now() -> Self {
        Self {
            counted: disccraft_transcode::reads_here_for_tests(),
            system: disccraft_platform::io_counts::read_so_far().map_or(0, |(bytes, _)| bytes),
            cpu: disccraft_platform::cpu_time::of_this_thread().unwrap_or_default(),
            at: Instant::now(),
        }
    }

    fn since(self, before: Self) -> Took {
        Took {
            counted: ReadsHere {
                bytes: self.counted.bytes.saturating_sub(before.counted.bytes),
                opens: self.counted.opens.saturating_sub(before.counted.opens),
                waited: self.counted.waited.saturating_sub(before.counted.waited),
            },
            system: self.system.saturating_sub(before.system),
            cpu: self.cpu.saturating_sub(before.cpu),
            wall: self.at.saturating_duration_since(before.at),
        }
    }
}

/// One step of the test: a gesture and the passes until what it started is done.
#[derive(Debug, Default)]
struct Step {
    name: String,
    /// The pass (or the gesture) that read the most on the window's thread by transcode's count, and the one that took
    /// the longest on the wall.
    most: Took,
    longest: Took,
    all: Took,
    passes: usize,
    /// The calls of the window's thread caught in its long passes (finding runs).
    calls: Vec<String>,
    /// The files transcode's readers read on the window's thread, by their names (finding runs): bytes, readings, and the
    /// calls that read a megabyte of one first.
    files: BTreeMap<String, (u64, u64, Option<String>)>,
    /// The files more than half of which (and more than [`THROUGH_FROM`]) one pass read: the file, the bytes read and its
    /// size.
    through: Vec<(PathBuf, u64, u64)>,
}

impl Step {
    fn add(&mut self, took: Took) {
        if took.counted.bytes > self.most.counted.bytes {
            self.most = took;
        }
        if took.wall > self.longest.wall {
            self.longest = took;
        }
        self.all.add(took);
        self.passes += 1;
    }
}

/// What the window's thread is doing, for the thread that looks at its calls when a pass takes long (finding runs).
#[derive(Default)]
struct Watched {
    since: Option<Instant>,
    looked: usize,
    calls: Vec<String>,
}

/// Looks at the calls of the thread named `thread` while it is in a pass for longer than 60 ms (a few times a pass).
fn start_watching(thread: String, watched: Arc<Mutex<Watched>>) {
    let _ = std::thread::Builder::new()
        .name("m1723-watch".to_owned())
        .spawn(move || {
            let mut last = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(15));
                if Arc::strong_count(&watched) == 1 {
                    return;
                }
                let due = {
                    let now = watched.lock().unwrap();
                    now.since.is_some_and(|since| {
                        since.elapsed() > Duration::from_millis(60)
                            && last.elapsed() > Duration::from_millis(50)
                            && now.looked < 4
                    })
                };
                if !due {
                    continue;
                }
                last = Instant::now();
                let threads = disccraft_platform::crash::other_threads();
                let Some(found) = threads
                    .iter()
                    .find(|calls| calls.name.as_deref() == Some(thread.as_str()))
                else {
                    continue;
                };
                let mut text = String::new();
                for place in &found.places {
                    let _ = writeln!(text, "  {place}");
                }
                let mut now = watched.lock().unwrap();
                if now.since.is_some() {
                    now.looked += 1;
                    now.calls.push(text);
                }
            }
        });
}

/// A project of `disc` with one file of each kind, used in a window as on screen, and what each step read.
struct Run {
    window: Window,
    disc: Disc,
    /// The media cache it has ([`Case`]).
    case: String,
    dir: PathBuf,
    files: BTreeMap<Kind, PathBuf>,
    /// Another copy of each file, put in its place by Replace.
    others: BTreeMap<Kind, PathBuf>,
    assets: BTreeMap<Kind, AssetId>,
    timelines: BTreeMap<Kind, TimelineId>,
    steps: Vec<Step>,
    watched: Option<Arc<Mutex<Watched>>>,
    /// What the window's thread did when a step went wrong (said as the step's name).
    said: Vec<String>,
}

/// A gesture of the window as its pass makes it: neither the photos nor what is worked out of the media files waited for.
fn in_a_pass<T>(window: &mut Window, gesture: impl FnOnce(&mut Window) -> T) -> T {
    let _photos = disccraft_photo::NoWait::begin(!window.app.wait_reads);
    let _media = disccraft_build::NoWait::begin(!window.app.wait_reads);
    gesture(window)
}

impl Run {
    /// The run of a project of `disc` with the files [`copied`] into `dir`, named `case` in what it tells.
    fn new(disc: Disc, dir: &Path, case: &str) -> Self {
        let (files, others) = (copied(dir, "a"), copied(dir, "b"));
        let mut window = Window::new();
        for _ in 0..3 {
            let _ = window.pass(Vec::new());
        }
        let kind = if disc == Disc::Dvd { "dvd" } else { "bluRay" };
        let _ = window.run("file.new", json!({ "kind": kind, "standard": "ntsc" }));
        match disc {
            Disc::Dvd => {}
            Disc::SdBluRay => {
                let _ = window.run("disc.setBlurayVideo", json!({ "video": "sd" }));
            }
            Disc::HdBluRay => {
                let _ = window.run("disc.setBlurayVideo", json!({ "video": "1080p23.976" }));
                let _ = window.run("disc.setBlurayCodec", json!({ "codec": "h264" }));
            }
        }
        window.app.wait_reads = false;
        window.app.wait_refresh = false;
        window.app.build_path = dir.join("disc").display().to_string();
        let watched = finding().then(|| {
            let watched = Arc::new(Mutex::new(Watched::default()));
            let thread = std::thread::current().name().unwrap_or_default().to_owned();
            start_watching(thread, Arc::clone(&watched));
            watched
        });
        Self {
            window,
            disc,
            case: case.to_owned(),
            dir: dir.to_path_buf(),
            files,
            others,
            assets: BTreeMap::new(),
            timelines: BTreeMap::new(),
            steps: Vec::new(),
            watched,
            said: Vec::new(),
        }
    }

    /// `gesture` measured as one pass of the window's.
    fn measured<T>(&mut self, step: &mut Step, gesture: impl FnOnce(&mut Window) -> T) -> T {
        if let Some(watched) = &self.watched {
            let mut now = watched.lock().unwrap();
            now.since = Some(Instant::now());
            now.looked = 0;
        }
        let before = Meters::now();
        let done = gesture(&mut self.window);
        let took = Meters::now().since(before);
        for read in disccraft_transcode::traced_reads_for_tests() {
            // (A file of its own size and more read in one pass: through, or again and again. Its head is not.)
            let size = std::fs::metadata(&read.path).map_or(0, |file| file.len());
            let head = size > HEAD_MOST && read.bytes <= HEAD_MOST;
            if read.bytes > THROUGH_FROM && read.bytes > size / 2 && !head {
                step.through.push((read.path.clone(), read.bytes, size));
            }
            let name = read.path.file_name().unwrap_or_default().to_string_lossy();
            let name = format!(
                "{}/{name}",
                read.path
                    .parent()
                    .and_then(Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy()
            );
            let file = step.files.entry(name).or_default();
            file.0 += read.bytes;
            file.1 += read.readings;
            if file.2.is_none() {
                file.2 = read.calls;
            }
        }
        if let Some(watched) = &self.watched {
            let mut now = watched.lock().unwrap();
            now.since = None;
            step.calls.append(&mut now.calls);
        }
        step.add(took);
        done
    }

    /// A step: `gesture`, made as the window's pass makes it, then passes until what it started is done.
    fn step(&mut self, name: &str, gesture: impl FnOnce(&mut Window)) {
        let mut step = Step {
            name: name.to_owned(),
            ..Step::default()
        };
        self.measured(&mut step, |window| in_a_pass(window, gesture));
        self.until_done(&mut step);
        self.steps.push(step);
    }

    /// An engine command as a step, as the window's pass runs it (put off while what it needs is read).
    fn command(&mut self, name: &str, id: &str, params: Value) {
        let mut answer = None;
        self.step(name, |window| {
            answer = Some(window.app.run_command_for(id, params.clone()));
        });
        if let Some(Err(error)) = answer
            && error != disccraft_engine::STILL_READING
        {
            self.said.push(format!("{name}: {id} {params}: {error}"));
        }
    }

    /// Passes until nothing the window started is still being read or worked out (and, in a finding run, until the
    /// process reads nothing more), at least three.
    fn until_done(&mut self, step: &mut Step) {
        let started = Instant::now();
        let mut quiet = 0;
        let mut passes = 0;
        loop {
            self.measured(step, |window| {
                let _ = window.pass(Vec::new());
            });
            passes += 1;
            let before = disccraft_platform::io_counts::read_so_far().map_or(0, |(bytes, _)| bytes);
            std::thread::sleep(Duration::from_millis(if finding() { 40 } else { 10 }));
            let after = disccraft_platform::io_counts::read_so_far().map_or(0, |(bytes, _)| bytes);
            let reading = finding() && after.saturating_sub(before) > 64 << 10;
            quiet = if reading || busy(&mut self.window) {
                0
            } else {
                quiet + 1
            };
            if (quiet >= 2 && passes >= 3) || started.elapsed() > LONGEST_WAIT {
                break;
            }
        }
    }

    /// The files dropped on the window, and passes until they are imported.
    fn import(&mut self) {
        let mut step = Step {
            name: "import (dropped)".to_owned(),
            ..Step::default()
        };
        let files: Vec<PathBuf> = self.files.values().cloned().collect();
        self.measured(&mut step, |window| {
            let _ = window.drop_pass(&files);
        });
        self.until_done(&mut step);
        self.steps.push(step);
        for (kind, path) in self.files.clone() {
            let found = self
                .window
                .app
                .session
                .project
                .assets
                .values()
                .find(|asset| Path::new(&asset.path) == path)
                .map(|asset| asset.id);
            let asset = found.or_else(|| {
                self.said
                    .push(format!("{kind:?} was not imported by a drop"));
                let mut answer = None;
                self.step(&format!("import {kind:?}"), |window| {
                    answer = window
                        .app
                        .run_command_for("asset.import", json!({ "path": path }))
                        .ok();
                });
                answer.and_then(|answer| answer["asset"].as_u64().map(AssetId))
            });
            if let Some(asset) = asset {
                let _ = self.assets.insert(kind, asset);
            }
        }
    }

    fn asset(&self, kind: Kind) -> Option<u64> {
        self.assets.get(&kind).map(|asset| asset.0)
    }

    /// Every step, in the order a user might take them.
    fn all_steps(&mut self) {
        self.import();
        for kind in KINDS {
            if let Some(asset) = self.assets.get(&kind).copied() {
                self.step(&format!("choose {kind:?}"), |window| {
                    window.app.select(Selection::Asset(asset));
                });
            }
        }
        for kind in KINDS.into_iter().filter(|kind| kind.is_video()) {
            self.timeline_of(kind);
        }
        let Some(main) = self.timelines.values().next().copied() else {
            self.said.push("no timeline was made".to_owned());
            return;
        };
        for kind in KINDS.into_iter().filter(|kind| kind.is_sound()) {
            if let Some(asset) = self.asset(kind) {
                self.command(
                    &format!("audio track {kind:?}"),
                    "timeline.addAudioTrack",
                    json!({ "timeline": main.0, "asset": asset }),
                );
            }
        }
        for kind in [Kind::Srt, Kind::Sup] {
            if let Some(asset) = self.asset(kind) {
                self.command(
                    &format!("subtitle track {kind:?}"),
                    "timeline.addSubtitleTrack",
                    json!({ "timeline": main.0, "asset": asset }),
                );
            }
        }
        for (kind, timeline) in self.timelines.clone() {
            // (The gate's run edits the timelines of a few kinds, the finding run's all of them: an edit is worked out for
            // the whole project, and the gate's run is to take a minute.)
            if finding() || EDITED.contains(&kind) {
                self.edits_of(kind, timeline);
            }
            if finding() || PREVIEWED.contains(&kind) {
                self.preview_of(kind, timeline);
            }
        }
        self.menus();
        self.step("check project", |window| {
            let ctx = window.ctx.clone();
            window.app.check_project(&ctx);
        });
        self.step("disc panel", |window| {
            window.app.show_panel(Panel::Disc);
        });
        self.step("usage", |window| {
            let _ = window.app.refresh_usage();
        });
        self.step("build panel", |window| {
            window.app.show_panel(Panel::Build);
        });
        for kind in KINDS.into_iter().filter(|kind| kind.is_video()) {
            if let Some(asset) = self.assets.get(&kind).copied() {
                self.step(&format!("revert {kind:?}"), |window| {
                    window.app.revert_to_original(asset);
                });
            }
        }
        // (As Replace Asset and Locate Asset do: M6.1725, what it asks of the new file is asked ahead.)
        for kind in KINDS {
            if let (Some(asset), Some(path)) = (
                self.assets.get(&kind).copied(),
                self.others.get(&kind).cloned(),
            ) {
                self.step(&format!("replace {kind:?}"), |window| {
                    window.app.relink_asset_to(asset, &path);
                });
                let assets = &self.window.app.session.project.assets;
                if assets
                    .get(&asset)
                    .is_none_or(|asset| Path::new(&asset.path) != path)
                {
                    self.said.push(format!("replace {kind:?}: not made"));
                }
            }
        }
        let saved = self.dir.join("m1723.dcproj");
        self.step("save", |window| {
            let ctx = window.ctx.clone();
            window.app.save_project_to(&ctx, &saved, true, None);
        });
        for undo in 1..=5 {
            self.command(&format!("undo {undo}"), "edit.undo", json!({}));
        }
        for redo in 1..=2 {
            self.command(&format!("redo {redo}"), "edit.redo", json!({}));
        }
        self.open_again(&saved);
    }

    /// A timeline of the video `kind`, opened in its viewer and the Monitor.
    fn timeline_of(&mut self, kind: Kind) {
        let Some(asset) = self.asset(kind) else {
            return;
        };
        let mut made = None;
        self.step(&format!("timeline {kind:?}"), |window| {
            made = window
                .app
                .run_command_for("timeline.create", json!({ "asset": asset }))
                .ok()
                .and_then(|made| made["timeline"].as_u64());
        });
        let Some(timeline) = made else {
            self.said.push(format!("timeline {kind:?}: not made"));
            return;
        };
        let _ = self.timelines.insert(kind, TimelineId(timeline));
        self.step(&format!("open timeline {kind:?}"), |window| {
            window
                .app
                .open_viewer(Selection::Timeline(TimelineId(timeline)));
        });
    }

    /// The edits of the timeline of the video `kind`, and its Monitor.
    fn edits_of(&mut self, kind: Kind, timeline: TimelineId) {
        let Some(asset) = self.asset(kind) else {
            return;
        };
        let second = TICKS_PER_SECOND;
        self.command(
            &format!("chapter {kind:?}"),
            "timeline.addChapter",
            json!({ "timeline": timeline.0, "time": second }),
        );
        self.command(
            &format!("join {kind:?}"),
            "timeline.appendVideo",
            json!({ "timeline": timeline.0, "asset": asset }),
        );
        let clip = |clip: u64| json!([{ "kind": "video", "clip": clip }]);
        self.command(
            &format!("trim {kind:?}"),
            "timeline.trimClips",
            json!({ "timeline": timeline.0, "clips": clip(1), "edge": "in", "by": second / 2 }),
        );
        self.command(
            &format!("move {kind:?}"),
            "timeline.moveClips",
            json!({ "timeline": timeline.0, "clips": clip(1), "by": second / 4 }),
        );
        self.step(&format!("monitor {kind:?}"), |window| {
            window.app.open_viewer(Selection::Timeline(timeline));
        });
        self.step(&format!("monitor seek {kind:?}"), |window| {
            let ctx = window.ctx.clone();
            window.app.set_monitor_playhead(
                &ctx,
                crate::monitor_show::OnMonitor::Timeline(timeline),
                1.5,
            );
        });
        self.step(&format!("monitor play {kind:?}"), |window| {
            let ctx = window.ctx.clone();
            window.app.toggle_playback(&ctx);
        });
        self.step(&format!("monitor stop {kind:?}"), |window| {
            window.app.stop_playback();
        });
    }

    /// The Project Preview of the timeline of the video `kind`, begun, moved on and closed.
    fn preview_of(&mut self, kind: Kind, timeline: TimelineId) {
        self.step(&format!("preview {kind:?}"), |window| {
            window
                .app
                .open_project_preview(json!({ "from": { "timeline": timeline.0 } }));
        });
        self.step(&format!("preview chapter {kind:?}"), |window| {
            let _ = window
                .app
                .run_query("preview.chapter", json!({ "chapter": 1 }));
        });
        // (As the window closes it. M6.1725: the window's preview was left open, and played on in the steps after it: after
        // a Replace, it made its next clip ready of the new file, which read its head on the window's thread.)
        self.step(&format!("preview closed {kind:?}"), |window| {
            let ctx = window.ctx.clone();
            window.app.close_project_preview_window(&ctx);
        });
    }

    /// A menu with the still, then the PSD, then each video as its background, in the Menu Viewer.
    fn menus(&mut self) {
        let mut made = None;
        self.step("menu", |window| {
            made = window
                .app
                .run_command_for("menu.create", json!({ "name": "Main" }))
                .ok()
                .and_then(|made| made["menu"].as_u64());
        });
        let Some(menu) = made else {
            self.said.push("menu: not made".to_owned());
            return;
        };
        self.step("open menu", |window| {
            window
                .app
                .open_viewer(Selection::Menu(disccraft_project::MenuId(menu)));
        });
        for kind in [Kind::Still, Kind::Psd] {
            if let Some(asset) = self.asset(kind) {
                self.command(
                    &format!("menu background {kind:?}"),
                    "menu.setBackground",
                    json!({ "menu": menu, "asset": asset }),
                );
            }
        }
        let videos = KINDS.into_iter().filter(|kind| kind.is_video());
        for kind in videos.filter(|kind| finding() || EDITED.contains(kind)) {
            if let Some(asset) = self.asset(kind) {
                self.command(
                    &format!("menu video {kind:?}"),
                    "menu.setBackground",
                    json!({ "menu": menu, "video": asset, "seconds": 2 }),
                );
            }
        }
    }

    /// The saved project opened again, its files copied to another folder first (none of them known to the process).
    fn open_again(&mut self, saved: &Path) {
        let (was, now) = (self.dir.join("a"), self.dir.join("again"));
        std::fs::create_dir_all(&now).unwrap();
        for (kind, path) in &self.files {
            let others = &self.others[kind];
            for file in [path, others] {
                let _ = std::fs::copy(file, now.join(file.file_name().unwrap())).unwrap();
            }
        }
        let escaped = |path: &Path| {
            let text = serde_json::to_string(&path.display().to_string()).unwrap();
            text.trim_matches('"').to_owned()
        };
        let text = std::fs::read_to_string(saved).unwrap();
        let moved = text
            .replace(&escaped(&was), &escaped(&now))
            .replace(&escaped(&self.dir.join("b")), &escaped(&now));
        let reopened = self.dir.join("m1723-again.dcproj");
        std::fs::write(&reopened, moved).unwrap();
        self.step("open", |window| window.app.open_or_tell(&reopened));
        let in_again = self
            .window
            .app
            .session
            .project
            .assets
            .values()
            .filter(|asset| Path::new(&asset.path).starts_with(&now))
            .count();
        if in_again == 0 {
            self.said.push(
                "open: no file of the project opened is in the folder it was copied to".to_owned(),
            );
        }
        self.step("check project opened", |window| {
            let ctx = window.ctx.clone();
            window.app.check_project(&ctx);
        });
    }

    /// The steps that read a file through in a pass ([`STILL_READ`] left out): the step, the file's name, the bytes read
    /// and its size.
    fn read_through(&self) -> Vec<(String, String, u64, u64)> {
        let mut found = Vec::new();
        for step in &self.steps {
            for (path, bytes, size) in &step.through {
                if still_read(&step.name, path, *bytes, *size) {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                found.push((step.name.clone(), name.into_owned(), *bytes, *size));
            }
        }
        found
    }

    /// What the steps read, a line each.
    fn told(&self, size: Size) -> String {
        let mut text = String::new();
        let mb = |bytes: u64| bytes as f64 / 1_048_576.0;
        for step in &self.steps {
            let _ = writeln!(
                text,
                "M1723 {} {} | {} s | {} | counted most {:.3} MB {} opens {} ms, all {:.3} MB {} opens | system all {:.3} MB | \
                 cpu all {} ms, longest pass {} ms wall {} ms cpu | wall all {} ms | {} passes",
                self.disc.name(),
                self.case,
                size.seconds,
                step.name,
                mb(step.most.counted.bytes),
                step.most.counted.opens,
                step.most.counted.waited.as_millis(),
                mb(step.all.counted.bytes),
                step.all.counted.opens,
                mb(step.all.system),
                step.all.cpu.as_millis(),
                step.longest.wall.as_millis(),
                step.longest.cpu.as_millis(),
                step.all.wall.as_millis(),
                step.passes,
            );
            // (As a crash record has them, for `cargo xtask symbolicate`.)
            let program = std::env::current_exe().unwrap_or_default();
            let program = program.file_name().unwrap_or_default().to_string_lossy();
            let symbols = disccraft_platform::crash::symbols_id().unwrap_or("unknown");
            for (name, (bytes, readings, calls)) in &step.files {
                let _ = writeln!(
                    text,
                    "M1723-FILE {} {} | {} s | {} | {name} {:.3} MB in {readings} readings",
                    self.disc.name(),
                    self.case,
                    size.seconds,
                    step.name,
                    mb(*bytes)
                );
                for call in calls.iter().flat_map(|calls| {
                    calls
                        .lines()
                        .map(str::trim)
                        .filter(|line| line.contains(": disccraft_") || line.contains(": craft_"))
                        .take(30)
                }) {
                    let _ = writeln!(text, "    {call}");
                }
            }
            for (path, bytes, file) in &step.through {
                let _ = writeln!(
                    text,
                    "M1723-THROUGH {} {} | {} s | {} | {} {:.3} MB in a pass, of {:.3} MB",
                    self.disc.name(),
                    self.case,
                    size.seconds,
                    step.name,
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    mb(*bytes),
                    mb(*file)
                );
            }
            for calls in &step.calls {
                let _ = writeln!(
                    text,
                    "=== M1723-CALLS {} {} | {} s | {}\nbuild: a test, symbols {symbols} ({program})",
                    self.disc.name(),
                    self.case,
                    size.seconds,
                    step.name
                );
                text.push_str(calls);
            }
        }
        for said in &self.said {
            let _ = writeln!(
                text,
                "M1723-SAID {} {} | {} s | {said}",
                self.disc.name(),
                self.case,
                size.seconds
            );
        }
        text
    }
}

/// Whether the window is still waiting for what it started: files opened, put off edits, the estimate or the check
/// worked out, what is worked out of the videos, the Monitor's picture, documents read.
fn busy(window: &mut Window) -> bool {
    let app = &window.app;
    if app.media_pending
        || app.refresh_job.is_some()
        || !app.put_off.is_empty()
        || !app.pending_reads.is_empty()
        || app.monitor_wanted.is_some()
        || app.monitor_loader.busy()
        || disccraft_build::any_still_looked_at()
    {
        return true;
    }
    let pending = window
        .app
        .session
        .execute("asset.pending", &json!({}))
        .unwrap_or_default();
    ["pending", "opening"].iter().any(|list| {
        pending
            .get(*list)
            .and_then(Value::as_array)
            .is_some_and(|ids| !ids.is_empty())
    })
}

/// The files of the test at `size`, or `None` without ffmpeg (or one it cannot make).
fn materials(size: Size) -> Option<BTreeMap<Kind, PathBuf>> {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return None;
    };
    let mut made = BTreeMap::new();
    for kind in KINDS {
        let Some(path) = material(&ffmpeg, kind, size) else {
            eprintln!("ffmpeg cannot make the {kind:?} file; skipping");
            return None;
        };
        let _ = made.insert(kind, path);
    }
    Some(made)
}

/// The files of the test copied into the folder `name` of `dir` (made by [`copy_into`]).
fn copied(dir: &Path, name: &str) -> BTreeMap<Kind, PathBuf> {
    KINDS
        .iter()
        .map(|kind| {
            (
                *kind,
                dir.join(name).join(format!("m1723.{}", kind.extension())),
            )
        })
        .collect()
}

/// `made` copied into the folders `a` and `b` of `dir` (files new to the process, and to a media cache).
fn copy_into(dir: &Path, made: &BTreeMap<Kind, PathBuf>) {
    for name in ["a", "b"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
        for (kind, to) in copied(dir, name) {
            let _ = std::fs::copy(&made[&kind], to).unwrap();
        }
    }
}

/// The media cache a window has, as the app has one (it always does: `disccraft_ui_egui::enable_media_cache`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    /// None (the command line's `--no-media-cache`).
    None,
    /// One that knows nothing of the files yet.
    New,
    /// One that a window that did the same steps with the same files filled before.
    Again,
}

impl Case {
    fn name(self) -> &'static str {
        match self {
            Self::None => "without a cache",
            Self::New => "new to the cache",
            Self::Again => "known to the cache",
        }
    }
}

/// The cases of a finding run (`DISCCRAFT_WINDOW_READS_CASES`: `none`, `new`, `again`, separated by commas; all three when
/// it is not set), and of the gate's: a media cache new to the files, as the window has.
fn cases() -> Vec<Case> {
    if !finding() {
        return vec![Case::New];
    }
    let asked = std::env::var("DISCCRAFT_WINDOW_READS_CASES")
        .unwrap_or_else(|_| "none,new,again".to_owned());
    asked
        .split(',')
        .filter_map(|case| match case.trim() {
            "none" => Some(Case::None),
            "new" => Some(Case::New),
            "again" => Some(Case::Again),
            _ => None,
        })
        .collect()
}

/// The sizes of the files: the larger in the gate's run (the heads of its files that the window reads, up to 32 MiB a time,
/// read the smaller whole); in a finding run, `DISCCRAFT_WINDOW_READS_SIZES` (`3`, `12`, separated by commas; both when it
/// is not set).
fn sizes() -> Vec<Size> {
    if !finding() {
        return vec![Size::LARGER];
    }
    let asked = std::env::var("DISCCRAFT_WINDOW_READS_SIZES").unwrap_or_else(|_| "3,12".to_owned());
    asked
        .split(',')
        .filter_map(|size| match size.trim() {
            "3" => Some(Size::SMALL),
            "12" => Some(Size::LARGER),
            _ => None,
        })
        .collect()
}

/// The steps of a project of `disc` in each case and size ([`cases`], [`sizes`]), each in a program of its own (this one,
/// again, for this test alone): the media cache is the process's, and the other tests have none. In a finding run what
/// each read is told, in the gate's a pass that reads a file through fails.
fn reads_of(disc: Disc, test: &str) {
    if let Ok(dir) = std::env::var("DISCCRAFT_WINDOW_READS_DIR") {
        steps_here(disc, Path::new(&dir));
        return;
    }
    let name = module_path!()
        .split_once("::")
        .map_or_else(|| test.to_owned(), |(_, path)| format!("{path}::{test}"));
    for size in sizes() {
        let Some(made) = materials(size) else {
            return;
        };
        let dir = TempDir::new("m1723").unwrap();
        copy_into(&dir, &made);
        let cache = dir.join("cache");
        for case in cases() {
            if case == Case::Again && !cache.is_dir() {
                // (Filled first by a window of its own.)
                let _ = steps_in_another_program(&name, &dir, size, Case::New, &cache);
            }
            let said = steps_in_another_program(&name, &dir, size, case, &cache);
            if finding() {
                println!("{said}");
            }
        }
    }
}

/// [`steps_here`] in this program run again for the test `name` alone, with the files in `dir` at `size`, in `case` (the
/// media cache in `cache`); what it printed (it fails when that program does).
fn steps_in_another_program(
    name: &str,
    dir: &Path,
    size: Size,
    case: Case,
    cache: &Path,
) -> String {
    let mut command = Command::new(std::env::current_exe().unwrap());
    let _ = command
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env("DISCCRAFT_WINDOW_READS_DIR", dir)
        .env("DISCCRAFT_WINDOW_READS_SECONDS", size.seconds.to_string())
        .env("DISCCRAFT_WINDOW_READS_CASE", case.name());
    if case != Case::None {
        let _ = command.env("DISCCRAFT_WINDOW_READS_CACHE", cache);
    }
    let ran = command.output().unwrap();
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(
        ran.status.success() && said.contains("test result: ok. 1 passed"),
        "{}: {said}{}",
        ran.status,
        String::from_utf8_lossy(&ran.stderr)
    );
    said
}

/// The steps of a project of `disc` with the files in `dir`, in this program (run again by [`reads_of`]).
fn steps_here(disc: Disc, dir: &Path) {
    if let Some(cache) = std::env::var_os("DISCCRAFT_WINDOW_READS_CACHE") {
        disccraft_engine::enable_media_cache(Path::new(&cache));
    }
    let seconds = std::env::var("DISCCRAFT_WINDOW_READS_SECONDS").unwrap_or_default();
    let size = if seconds == Size::SMALL.seconds.to_string() {
        Size::SMALL
    } else {
        Size::LARGER
    };
    let case = std::env::var("DISCCRAFT_WINDOW_READS_CASE").unwrap_or_default();
    disccraft_transcode::count_reads_for_tests();
    disccraft_transcode::trace_reads_for_tests(true);
    // (`DISCCRAFT_WINDOW_READS_CALLS=0`: not the calls, which take long to note; `=1`: the gate's run notes them too.)
    let calls = std::env::var("DISCCRAFT_WINDOW_READS_CALLS").unwrap_or_default();
    disccraft_transcode::trace_read_calls_for_tests(match calls.as_str() {
        "0" => false,
        "1" => true,
        _ => finding(),
    });
    let mut run = Run::new(disc, dir, &case);
    let started = Instant::now();
    run.all_steps();
    let text = run.told(size);
    if finding() {
        println!(
            "\n{text}M1723-TOOK {} {case} | {} s | {} s",
            disc.name(),
            size.seconds,
            started.elapsed().as_secs()
        );
        return;
    }
    let through = run.read_through();
    assert!(
        through.is_empty(),
        "the window's thread read files through in a pass: {through:?}\n{text}"
    );
}

#[test]
fn a_dvds_window_reads_no_file_through() {
    reads_of(Disc::Dvd, "a_dvds_window_reads_no_file_through");
}

#[test]
fn an_sd_blu_rays_window_reads_no_file_through() {
    reads_of(
        Disc::SdBluRay,
        "an_sd_blu_rays_window_reads_no_file_through",
    );
}

#[test]
fn an_hd_blu_rays_window_reads_no_file_through() {
    reads_of(
        Disc::HdBluRay,
        "an_hd_blu_rays_window_reads_no_file_through",
    );
}
