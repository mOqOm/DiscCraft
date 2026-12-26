//! M6.830: subtitle tracks that are a disc's own pictures (a Blu-ray's `.sup`, a DVD's VobSub) in the Monitor and the
//! preview. The track is read on a thread of its own ([`disccraft_build::PictureTrack`]: as long as the build needs
//! to load it) and kept as the disc has it; the window decodes the picture on screen, once.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, SystemTime};

use disccraft_build::PictureTrack;
use disccraft_project::{DiscKind, SubtitleTrack, TimelineId};

use crate::DiscCraftApp;
use crate::subtitles::ShownSubtitle;

/// How soon the window looks again while a track is read.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The most tracks kept (a film's is some ten megabytes).
const MOST_KEPT: usize = 4;

/// A file's size and time of change (none for a file that is not there).
type Stamp = Option<(u64, SystemTime)>;

/// What a track is read for: its file and how that was when it was read, the disc, and the timeline's edits.
#[derive(Clone, Debug)]
struct Wanted {
    path: PathBuf,
    kind: DiscKind,
    frame: (u16, u16),
    track: SubtitleTrack,
    /// The `.sup` or the `.idx`, and the `.sub`.
    stamps: [Stamp; 2],
}

impl Wanted {
    /// Whether this is the same track read for the same disc (its file may have changed since).
    fn is(&self, path: &Path, kind: DiscKind, frame: (u16, u16), track: &SubtitleTrack) -> bool {
        self.path == path
            && self.kind == kind
            && self.frame == frame
            && self.track.stream == track.stream
            && self.track.spans == track.spans
    }
}

/// The tracks read lately.
#[derive(Default)]
pub(crate) struct PictureSubtitles {
    /// With a number of its own each; `None` for one that cannot be read. The oldest first.
    read: Vec<(u64, Wanted, Option<Arc<PictureTrack>>)>,
    /// The one being read: one at a time, so that a clip trimmed again and again does not start a crowd of them.
    reading: Option<(Wanted, Receiver<Result<PictureTrack, String>>)>,
    /// How many were read (the next one's number).
    pub(crate) count: u64,
}

/// A picture of a track that is shown.
#[derive(Clone)]
pub(crate) struct ShownPicture {
    pub(crate) track: Arc<PictureTrack>,
    /// The number of the track among those read, and of the picture in it.
    pub(crate) id: u64,
    pub(crate) number: usize,
}

/// Which picture it is: the window keeps what it has drawn by this ([`ShownSubtitle`]'s whole).
impl std::fmt::Debug for ShownPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ShownPicture({} of track {})", self.number, self.id)
    }
}

fn stamps(path: &Path) -> [Stamp; 2] {
    [path.to_path_buf(), path.with_extension("sub")].map(|path| {
        let file = std::fs::metadata(path).ok()?;
        Some((file.len(), file.modified().ok()?))
    })
}

impl PictureSubtitles {
    fn keep(&mut self, wanted: Wanted, track: Option<Arc<PictureTrack>>) {
        if self.read.len() >= MOST_KEPT {
            let _ = self.read.remove(0);
        }
        self.read.push((self.count, wanted, track));
        self.count = self.count.saturating_add(1);
    }
}

impl DiscCraftApp {
    /// The file of subtitle track `track` of `timeline` when it holds a disc's own pictures.
    pub(crate) fn picture_track_path(&self, timeline: TimelineId, track: usize) -> Option<PathBuf> {
        let project = &self.session.project;
        let track = project.timeline(timeline)?.subtitles.get(track)?;
        let path = Path::new(&project.assets.get(&track.asset)?.path);
        disccraft_build::is_picture_track(path).then(|| path.to_path_buf())
    }

    /// M6.1354: where the last picture subtitle track `track` of `timeline` shows ends on the timeline, seconds, when the
    /// track is a disc's own pictures ([`disccraft_build::picture_subtitles_end`]: the title goes on to it, as to the
    /// end of a subtitle of text). `None` for a track of text, or one that shows no picture.
    pub(crate) fn picture_subtitles_seconds(
        &self,
        timeline: TimelineId,
        track: usize,
    ) -> Option<f64> {
        let path = self.picture_track_path(timeline, track)?;
        let track = self
            .session
            .project
            .timeline(timeline)?
            .subtitles
            .get(track)?;
        disccraft_build::picture_subtitles_end(&path, track)
            .map(|end| crate::timeline_view::ticks_to_seconds(end.0))
    }

    /// Forgets what was read from `path` when the file has changed since.
    pub(crate) fn look_at_picture_file(&mut self, path: &Path) {
        let now = stamps(path);
        self.picture_subtitles
            .read
            .retain(|(_, wanted, _)| wanted.path != path || wanted.stamps == now);
    }

    /// What subtitle track `number` of `timeline`, of the pictures in `path`, shows at `seconds`. Nothing while it is
    /// being read ([`Self::poll_picture_subtitles`] takes it in), nor when it cannot be read.
    pub(crate) fn picture_subtitle(
        &mut self,
        (timeline, number): (TimelineId, usize),
        path: &Path,
        seconds: f64,
    ) -> Option<ShownSubtitle> {
        let project = &self.session.project;
        let kind = project.settings.kind;
        let track = project.timeline(timeline)?.subtitles.get(number)?.clone();
        // M6.1397: the frame of the title's own format, as the disc scales the pictures.
        let frame = self.title_subtitle_frame(timeline);
        let is = |(_, wanted, _): &&(u64, Wanted, Option<Arc<PictureTrack>>)| {
            wanted.is(path, kind, frame, &track)
        };
        if self.picture_subtitles.read.iter().find(is).is_none() {
            self.read_picture_track(Wanted {
                path: path.to_path_buf(),
                kind,
                frame,
                track: track.clone(),
                stamps: stamps(path),
            });
        }
        let (id, _, read) = self.picture_subtitles.read.iter().find(is)?;
        let read = read.as_ref()?;
        let at = disccraft_project::Tick(crate::timeline_view::seconds_to_ticks(seconds));
        Some(ShownSubtitle {
            frame: Some(frame),
            ..ShownSubtitle::of_picture(ShownPicture {
                number: read.shown_at(at)?,
                track: Arc::clone(read),
                id: *id,
            })
        })
    }

    /// Starts reading `wanted` on a thread of its own, unless one is being read. The headless test window, which waits
    /// for reads ([`DiscCraftApp::wait_reads`]), reads it at once.
    fn read_picture_track(&mut self, wanted: Wanted) {
        if self.picture_subtitles.reading.is_some() {
            return;
        }
        let asked = wanted.clone();
        let read = move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                PictureTrack::read(&asked.path, asked.kind, asked.frame, &asked.track)
                    .map_err(|error| error.to_string())
            }))
            .unwrap_or_else(|_| Err("internal error while reading subtitles".to_owned()))
        };
        if self.wait_reads {
            let found = read();
            self.take_picture_track(wanted, found);
            return;
        }
        let (send, found) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("subtitle-pictures".to_owned())
            .spawn(move || {
                let _ = send.send(read());
            });
        match started {
            Ok(_) => self.picture_subtitles.reading = Some((wanted, found)),
            Err(error) => self.take_picture_track(wanted, Err(error.to_string())),
        }
    }

    /// Keeps the track read for `wanted`; why it cannot be read is said in the status bar, once.
    fn take_picture_track(&mut self, wanted: Wanted, found: Result<PictureTrack, String>) {
        let track = match found {
            Ok(track) => Some(Arc::new(track)),
            Err(error) => {
                self.status = crate::undecoded::error_words(&error);
                None
            }
        };
        self.picture_subtitles.keep(wanted, track);
    }

    /// Takes in the track that was being read.
    pub(crate) fn poll_picture_subtitles(&mut self, ctx: &egui::Context) {
        let Some((wanted, coming)) = self.picture_subtitles.reading.take() else {
            return;
        };
        match coming.try_recv() {
            Ok(found) => self.take_picture_track(wanted, found),
            Err(TryRecvError::Disconnected) => self.take_picture_track(
                wanted,
                Err("internal error while reading subtitles".to_owned()),
            ),
            Err(TryRecvError::Empty) => {
                self.picture_subtitles.reading = Some((wanted, coming));
                ctx.request_repaint_after(LOOK_AGAIN);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )]
    use crate::subtitles::ShownSubtitle;
    use crate::ui_test::Window;
    use disccraft_project::{SubtitleSpan, Tick, TimelineId};
    use serde_json::json;

    /// A `.sup` of one picture, 480 x 90 white pixels at (720, 900) of 1920 x 1080, from `start` for a second.
    fn sup(start: u32) -> Vec<u8> {
        let mut file = Vec::new();
        let mut segment = |seconds: u32, kind: u8, body: &[u8]| {
            file.extend_from_slice(b"PG");
            file.extend_from_slice(&(seconds * 90_000).to_be_bytes());
            file.extend_from_slice(&[0, 0, 0, 0, kind]);
            file.extend_from_slice(&u16::try_from(body.len()).unwrap().to_be_bytes());
            file.extend_from_slice(body);
        };
        let video = [7, 128, 4, 56, 0x10];
        // An epoch start with one object of palette 0 at its place.
        let shows = [0, 1, 0x80, 0, 0, 1, 0, 0, 0, 0, 2, 208, 3, 132];
        segment(start, 0x16, &[&video[..], &shows].concat());
        segment(start, 0x14, &[0, 0, 1, 235, 128, 128, 255]);
        // 90 lines, each a run of 480 pixels of colour 1.
        let lines = [0, 0xC1, 0xE0, 1, 0, 0].repeat(90);
        let size = [0, 0, 0, 0xC0, 0, 2, 32, 1, 224, 0, 90];
        segment(start, 0x15, &[&size[..], &lines].concat());
        segment(start, 0x80, &[]);
        segment(start + 1, 0x16, &[&video[..], &[0, 2, 0, 0, 0, 0]].concat());
        segment(start + 1, 0x80, &[]);
        file
    }

    /// A window with a timeline whose subtitle track is the file at `path`.
    fn window(path: &std::path::Path) -> (Window, TimelineId) {
        let mut window = Window::new();
        let asset = window.run("asset.import", json!({ "path": path }))["asset"].clone();
        let timeline = window.app.session.project.add_empty_timeline(None).unwrap();
        window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": timeline.0, "asset": asset }),
        );
        (window, timeline)
    }

    /// Where the Monitor draws `shown` in a frame of 720 x 480 points, and the first pixel it is drawn with.
    fn drawn(window: &mut Window, shown: &ShownSubtitle) -> (egui::Rect, Option<egui::Color32>) {
        let frame = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0));
        let app = &mut window.app;
        let mut at = egui::Rect::NOTHING;
        let mut output = window.ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            at = app.draw_shown_subtitle(ui.ctx(), &painter, (frame, frame), shown);
        });
        let colour = output
            .textures_delta
            .set
            .values()
            .flatten()
            .filter(|delta| delta.image.size() == [180, 40])
            .map(|delta| {
                let egui::ImageData::Color(picture) = &delta.image;
                picture.pixels[0]
            })
            .next();
        output.textures_delta.clear();
        (at, colour)
    }

    /// M6.830: a `.sup` track is shown in the Monitor as a DVD shows it, read once however long it is on screen, and
    /// again when its file or the timeline changes; before, nothing was shown and the status bar said "invalid menu".
    #[test]
    fn a_blurays_subtitles_are_shown_in_the_monitor() {
        let dir = disccraft_test_support::TempDir::new("monitor-sup").unwrap();
        let path = dir.join("film.sup");
        std::fs::write(&path, sup(1)).unwrap();
        let (mut window, timeline) = window(&path);
        window.app.status.clear();
        window.app.load_timeline_cues(timeline);
        assert!(window.app.monitor_subtitle(timeline, 0.9).is_none());
        let shown = window.app.monitor_subtitle(timeline, 1.5).unwrap();
        assert!(!shown.editable);
        assert!(window.app.monitor_subtitle(timeline, 2.1).is_none());
        assert_eq!(window.app.status, "");
        let (at, colour) = drawn(&mut window, &shown);
        let place = egui::Rect::from_min_size(egui::pos2(270.0, 400.0), egui::vec2(180.0, 40.0));
        assert_eq!((at, colour), (place, Some(egui::Color32::WHITE)));
        // Kept: neither the file nor the picture is taken again.
        for _ in 0..50 {
            let shown = window.app.monitor_subtitle(timeline, 1.7).unwrap();
            assert_eq!(drawn(&mut window, &shown), (place, None));
        }
        assert_eq!(window.app.picture_subtitles.count, 1);

        // Two seconds of film put in front of it.
        let second = 254_016_000_000;
        let found = window.app.session.project.timelines.get_mut(&timeline);
        found.unwrap().subtitles[0].spans = vec![SubtitleSpan {
            start: Tick(0),
            end: None,
            offset: Tick(2 * second),
        }];
        assert!(window.app.monitor_subtitle(timeline, 1.5).is_none());
        assert!(window.app.monitor_subtitle(timeline, 3.5).is_some());
        assert_eq!(window.app.picture_subtitles.count, 2);

        // The file made again, two seconds earlier: seen after the next command.
        std::fs::write(&path, [sup(0), sup(9)].concat()).unwrap();
        window.run("timeline.list", json!({}));
        assert!(window.app.monitor_subtitle(timeline, 2.5).is_some());
        assert!(window.app.monitor_subtitle(timeline, 3.5).is_none());
        assert_eq!(window.app.picture_subtitles.count, 3);

        // A file that is none: said once.
        std::fs::write(&path, b"no subtitles").unwrap();
        window.run("timeline.list", json!({}));
        assert!(window.app.monitor_subtitle(timeline, 2.5).is_none());
        assert!(
            window.app.status.contains("not a whole PGS"),
            "{}",
            window.app.status
        );
        window.app.status.clear();
        assert!(window.app.monitor_subtitle(timeline, 2.5).is_none());
        assert_eq!(window.app.status, "");
    }

    /// M6.1354: a timeline goes on in black to the end of its subtitles that are a disc's own pictures, as the disc's
    /// title does (as to the end of a subtitle of text, M6.1348): a second of video, a `.sup`'s picture from 3 s to 4 s.
    #[test]
    fn a_timeline_goes_on_to_the_end_of_its_pictures() {
        let dir = disccraft_test_support::TempDir::new("timeline-sup-end").unwrap();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 1);
        let path = dir.join("late.sup");
        std::fs::write(&path, sup(3)).unwrap();
        let mut window = Window::new();
        let film = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": film }));
        let id = TimelineId(made["timeline"].as_u64().unwrap());
        let fps = 30_000.0 / 1_001.0;
        window.app.select(crate::app::Selection::Timeline(id));
        let _ = window.settle_media();
        let video = window.app.timeline_seconds(id);
        assert!(video < 2.0, "{video}");
        let asset = window.run("asset.import", json!({ "path": path }))["asset"].clone();
        window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": id.0, "asset": asset }),
        );
        assert_eq!(window.app.picture_subtitles_seconds(id, 0), Some(4.0));
        let seconds = window.app.timeline_seconds(id);
        assert!((seconds - 120.0 / fps).abs() < 1e-9, "{seconds}");
        let clips = window.app.timeline_clips(id);
        assert_eq!(window.app.black_until(id, &clips, 3.5), Some(seconds));
        assert!(window.app.chapter_fits(id, 3.5));
    }

    /// The window goes on while the track is read on its thread.
    #[test]
    fn a_track_is_read_off_the_windows_thread() {
        let dir = disccraft_test_support::TempDir::new("monitor-sup-thread").unwrap();
        let path = dir.join("film.sup");
        std::fs::write(&path, sup(1)).unwrap();
        let (mut window, timeline) = window(&path);
        window.app.wait_reads = false;
        assert!(window.app.monitor_subtitle(timeline, 1.5).is_none());
        let ctx = window.ctx.clone();
        let started = std::time::Instant::now();
        while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            window.app.poll_picture_subtitles(&ctx);
            if window.app.monitor_subtitle(timeline, 1.5).is_some() {
                assert_eq!(window.app.picture_subtitles.count, 1);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the track was not read");
    }

    /// M6.1522: what the window offers on a track of a disc's subtitle pictures is what the engine does with them:
    /// Timeline ▸ Export Subtitles ▸ is grey for it (they have no text) and not for a track of text beside it, the
    /// Monitor's Add Subtitle is grey while it is the track shown, and a copied subtitle clip is not pasted onto it (Edit ▸
    /// Paste is grey). Before, each was there to be chosen and stopped at "expected a start and an end timecode".
    #[test]
    fn a_track_of_pictures_takes_no_text() {
        use crate::i18n::tl;
        use crate::menu_model::MenuCommand;
        use crate::workspace::Panel;
        let dir = disccraft_test_support::TempDir::new("picture-track-no-text").unwrap();
        let path = dir.join("film.sup");
        std::fs::write(&path, sup(1)).unwrap();
        let (mut window, timeline) = window(&path);
        window.ctx.enable_accesskit();
        window.app.select(crate::app::Selection::Timeline(timeline));
        for panel in [Panel::TimelineViewer, Panel::Monitor] {
            window.app.show_panel(panel);
        }
        let _ = window.settle();
        // Whether the Monitor's Add Subtitle can be pressed (`None`: it is not there).
        let add = |window: &Window| {
            let buttons = window.buttons();
            let found = buttons.iter().find(|(name, _)| name == tl!("Add Subtitle"));
            found.map(|(_, on)| *on)
        };
        assert_eq!(add(&window), Some(false), "Add Subtitle on the pictures");
        let copied = |from| crate::subtitle_clips::CueClip {
            length: crate::timeline_view::seconds_to_ticks(1.0),
            text: "One".to_owned(),
            look: disccraft_project::CueLook::default(),
            image: None,
            from: (timeline, from),
        };
        window.app.cue_clipboard = Some(copied(0));
        assert_eq!(window.app.subtitle_paste_track(), None);
        // A track of text beside it, shown in the Monitor.
        let srt = dir.join("en.srt");
        std::fs::write(&srt, "1\n00:00:10,000 --> 00:00:11,000\nOne\n").unwrap();
        let asset = window.run("asset.import", json!({ "path": srt }))["asset"].clone();
        window.run(
            "timeline.addSubtitleTrack",
            json!({ "timeline": timeline.0, "asset": asset }),
        );
        window.app.show_subtitle(timeline, Some(1));
        let _ = window.settle();
        let rows = crate::menu_bar_tests::rows(&window.app);
        let export = |track| {
            rows.iter()
                .find(|row| row.command == Some(MenuCommand::ExportSubtitles(timeline, track)))
                .map(|row| row.enabled)
        };
        assert_eq!((export(0), export(1)), (Some(false), Some(true)));
        assert_eq!(add(&window), Some(true), "Add Subtitle on the text");
        window.app.cue_clipboard = Some(copied(1));
        assert_eq!(window.app.subtitle_paste_track(), Some((timeline, 1)));
    }
}
