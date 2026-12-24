//! M6.1336: the length a picture put on a timeline is shown for (Encore's Edit Still Duration). A picture chosen in File ▸
//! Import ▸ Timeline…, dropped on a timeline's video track, or chosen in the Project panel for New Timeline (M6.1387),
//! becomes a still clip as long as asked here. As in
//! Encore (encore-behavior 9.86): the dialog starts at the Preferences' still duration, OK keeps the seconds typed as
//! that duration (whole seconds, a typed fraction rounded), and Cancel puts the pictures on all the same, for the
//! Preferences' duration. Once Don't show again was ticked the pictures go on for that duration without asking (until
//! Preferences ▸ General ▸ Reset Warning Dialogs).

use crate::app::DiscCraftApp;
use crate::i18n::tl;
use crate::widgets::CraftWidgets as _;
use craft_ui::sections::DialogRole;
use disccraft_project::TimelineId;
use serde_json::json;
use std::path::PathBuf;

/// The dialog's width.
const WIDTH: f32 = 320.0;

/// What a still duration is asked for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum StillThen {
    /// The files chosen in File ▸ Import ▸ Timeline…, of which some are pictures.
    Import(Vec<PathBuf>),
    /// A picture (asset id) dropped on a timeline's video track.
    Drop(TimelineId, u64),
    /// A picture (asset id) chosen for Timeline ▸ New Timeline (M6.1387).
    Create(u64),
}

/// The open dialog: the seconds typed, Don't show again, and what follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StillAsk {
    /// The still duration, in seconds.
    pub(crate) seconds: u32,
    /// Don't show again.
    pub(crate) hide: bool,
    /// What it is asked for.
    pub(crate) then: StillThen,
}

impl DiscCraftApp {
    /// Asks the still duration of the pictures of `then`, or puts them on at once when the dialog is turned off.
    pub(crate) fn ask_still_duration(&mut self, then: StillThen) {
        let seconds = self.timeline_prefs.still_seconds.max(1);
        if crate::workspace::load_hide_still_duration() {
            self.put_stills(then, seconds);
            return;
        }
        self.still_prompt = Some(StillAsk {
            seconds,
            hide: false,
            then,
        });
    }

    /// The dialog of [`Self::ask_still_duration`]: OK puts the pictures on for the seconds typed and keeps them as the
    /// Preferences' still duration; Cancel (or closing the dialog) puts them on for the Preferences' duration, as
    /// Encore's Cancel does.
    pub(crate) fn show_still_prompt(&mut self, ui: &mut egui::Ui) {
        let Some(mut ask) = self.still_prompt.clone() else {
            return;
        };
        let answer = crate::widgets::dialog("still_prompt", tl!("Edit Still Duration"))
            .button(tl!("OK"), DialogRole::Accept)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.horizontal(|ui| {
                    ui.label(tl!("Still duration:"));
                    let _ = ui.add(
                        crate::widgets::Number::new(&mut ask.seconds)
                            .range(1..=3600)
                            .suffix(tl!(" s")),
                    );
                });
                ui.add_space(crate::theme::GAP);
                let _ = ui.check(&mut ask.hide, tl!("Don't show again"));
            });
        match answer {
            crate::widgets::DialogAnswer::Open => self.still_prompt = Some(ask),
            crate::widgets::DialogAnswer::Picked(0) => {
                self.still_prompt = None;
                if ask.hide
                    && let Err(error) = crate::workspace::save_hide_still_duration(true)
                {
                    self.status = error;
                }
                let seconds = ask.seconds.clamp(1, 3600);
                if seconds != self.timeline_prefs.still_seconds {
                    let mut prefs = self.timeline_prefs.clone();
                    prefs.still_seconds = seconds;
                    if let Err(error) = crate::workspace::save_timeline_prefs(&prefs) {
                        self.status = error;
                    }
                    self.timeline_prefs = prefs;
                }
                self.put_stills(ask.then, seconds);
            }
            _ => {
                self.still_prompt = None;
                let seconds = self.timeline_prefs.still_seconds.max(1);
                self.put_stills(ask.then, seconds);
            }
        }
    }

    /// Puts the pictures of `then` on as still clips of `seconds`.
    fn put_stills(&mut self, then: StillThen, seconds: u32) {
        match then {
            StillThen::Import(paths) => self.import_timeline_paths_for(&paths, Some(seconds)),
            StillThen::Create(item) => {
                self.create_timeline_of(disccraft_project::AssetId(item), Some(seconds));
            }
            StillThen::Drop(timeline, item) => {
                let params =
                    json!({ "timeline": timeline.0, "asset": item, "stillSeconds": seconds });
                if self.run_command("timeline.appendVideo", params).is_some() {
                    self.status = tl!("Added a video clip").to_string();
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use crate::app::Selection;
    use crate::i18n::tl;
    use disccraft_project::{AssetKind, TimelineId};

    /// A picture of 64 x 48, bright red, as a PNG.
    fn red_png(path: &std::path::Path) {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<u8> = (0..64 * 48).flat_map(|_| [230_u8, 20, 20]).collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// M6.1336: File ▸ Import ▸ Timeline… of a picture asks its still duration (the Preferences' to start with, Encore's
    /// Edit Still Duration) and makes a timeline of one still clip that long, which the Monitor shows as the disc does
    /// (the picture placed as on the disc's frame). As in Encore, OK keeps the seconds typed as the
    /// Preferences' duration and Cancel makes the timeline all the same, for the Preferences' duration. With Don't show
    /// again the next picture goes on without asking, for the Preferences' duration, and Reset Warning Dialogs asks
    /// again. A picture dropped on a timeline is asked for too, and goes on after its clips.
    #[test]
    fn a_picture_on_a_timeline_asks_its_still_duration() {
        crate::workspace::save_hide_still_duration(false).unwrap();
        let dir = disccraft_test_support::TempDir::new("ui-still-duration").unwrap();
        let png = dir.join("photo.png");
        red_png(&png);
        let mut window = crate::ui_test::Window::new();
        window.app.timeline_prefs.still_seconds = 4;
        window.app.import_timeline_paths(std::slice::from_ref(&png));
        let _ = window.settle();
        assert!(
            window.shows(tl!("Edit Still Duration")),
            "{:?}",
            window.shown
        );
        assert_eq!(window.app.still_prompt.as_ref().unwrap().seconds, 4);
        window.app.still_prompt.as_mut().unwrap().seconds = 9;
        let _ = window.settle();
        let _ = window.click(tl!("Cancel"));
        assert_eq!(window.app.still_prompt, None);
        let cancelled = window
            .app
            .session
            .project
            .timelines
            .values()
            .last()
            .unwrap();
        assert_eq!(cancelled.video_trim(0).end, Some(120));
        assert_eq!(window.app.timeline_prefs.still_seconds, 4);

        window.app.import_timeline_paths(std::slice::from_ref(&png));
        window.app.still_prompt.as_mut().unwrap().seconds = 3;
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        assert_eq!(window.app.still_prompt, None);
        assert_eq!(window.app.timeline_prefs.still_seconds, 3);
        assert_eq!(crate::workspace::load_timeline_prefs().still_seconds, 3);
        let (id, timeline) = window
            .app
            .session
            .project
            .timelines
            .iter()
            .last()
            .map(|(id, timeline)| (*id, timeline.clone()))
            .unwrap();
        let rate = window.app.session.project.settings.frame_rate();
        assert_eq!(timeline.video_trim(0).end, Some(90));
        assert_eq!(
            window.app.session.project.assets[&timeline.video].kind,
            AssetKind::Image
        );
        // The Monitor shows the picture: red in the middle, and (M6.1353) out to the sides: it shows the part of the disc's
        // frame the pictures fill, as for a video, which this 4:3 picture fills on a 4:3 title (it showed the DVD's 720
        // pixels, black at their sides).
        window.app.select(Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle_media();
        // The timeline shows the picture along the clip.
        assert!(window.app.still_thumbs.values().any(Option::is_some));
        let frame = disccraft_engine::still_clip_frame(&window.app.session.project, id, 0).unwrap();
        let (width, height, rgb) = frame;
        let at = |x: u32, y: u32| {
            let index = ((y * width + x) * 3) as usize;
            [rgb[index], rgb[index + 1], rgb[index + 2]]
        };
        let middle = at(width / 2, height / 2);
        assert!(middle[0] > 180 && middle[1] < 80, "{middle:?}");
        assert_eq!((width, height), (640, 480));
        let side = at(2, height / 2);
        assert!(side[0] > 180 && side[1] < 80, "{side:?}");
        assert!((window.app.timeline_seconds(id) - 90.0 / rate.as_f64()).abs() < 1e-9);

        // Don't show again: the next goes on for the Preferences' three seconds without asking.
        window.app.import_timeline_paths(std::slice::from_ref(&png));
        let _ = window.settle();
        let _ = window.click(tl!("Don't show again"));
        let _ = window.click(tl!("OK"));
        assert!(crate::workspace::load_hide_still_duration());
        assert_eq!(window.app.session.project.timelines.len(), 3);
        window.app.import_timeline_paths(std::slice::from_ref(&png));
        assert_eq!(window.app.still_prompt, None);
        assert_eq!(window.app.session.project.timelines.len(), 4);
        let newest = window
            .app
            .session
            .project
            .timelines
            .values()
            .last()
            .unwrap();
        assert_eq!(newest.video_trim(0).end, Some(90));

        // Reset Warning Dialogs asks again; a picture dropped on the first timeline is asked for and goes after its clip.
        crate::workspace::save_hide_still_duration(false).unwrap();
        let asset = timeline.video.0;
        window.app.drop_on_timeline(id, asset);
        assert!(window.app.still_prompt.is_some());
        window.app.still_prompt.as_mut().unwrap().seconds = 2;
        let _ = window.settle();
        let _ = window.click(tl!("OK"));
        let found = window.app.session.project.timeline(id).unwrap();
        assert_eq!(found.videos().len(), 2);
        assert_eq!(found.video_trim(1).end, Some(60));
        assert_eq!(found.chapters.len(), 2);
        let _: TimelineId = id;
    }

    /// M6.1387: Timeline ▸ New Timeline (Ctrl+T) with a picture chosen in the Project panel asks its still duration, as
    /// Import ▸ Timeline… does, and makes a timeline of one still clip as long; with a sound chosen, a timeline of the
    /// sound with no video; with a subtitle file chosen, an empty timeline. The picture made a still clip of ten hours,
    /// and the sound and the subtitle file a timeline whose video they were, which could not be read. The Project
    /// panel's right-click ▸ New ▸ Timeline does the same (it made an empty timeline of a sound or a picture).
    #[test]
    fn new_timeline_of_a_chosen_picture_sound_or_subtitle_file() {
        use serde_json::json;
        crate::workspace::save_hide_still_duration(false).unwrap();
        let dir = disccraft_test_support::TempDir::new("ui-new-timeline-of").unwrap();
        let png = dir.join("photo.png");
        red_png(&png);
        let wav = dir.join("song.wav");
        // A second of mono silence at 48 kHz.
        let samples: u32 = 48_000;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&wav, bytes).unwrap();
        let srt = dir.join("words.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nHello\n\n").unwrap();
        let mut window = crate::ui_test::Window::new();
        window.app.timeline_prefs.still_seconds = 4;
        let newest = |window: &crate::ui_test::Window| {
            let timelines = &window.app.session.project.timelines;
            timelines.values().last().cloned().unwrap()
        };
        let new_timeline_of = |window: &mut crate::ui_test::Window, path: &std::path::Path| {
            let asset = window
                .run("asset.import", json!({ "path": path }))
                .get("asset")
                .and_then(serde_json::Value::as_u64)
                .unwrap();
            window
                .app
                .select(Selection::Asset(disccraft_project::AssetId(asset)));
            let _ = window.settle();
            let _ = window.press(egui::Key::T, egui::Modifiers::COMMAND);
            let _ = window.settle();
            asset
        };
        let picture = new_timeline_of(&mut window, &png);
        assert!(
            window.shows(tl!("Edit Still Duration")),
            "{:?}",
            window.shown
        );
        assert!(window.app.session.project.timelines.is_empty());
        let _ = window.click(tl!("OK"));
        let made = newest(&window);
        assert_eq!(made.video.0, picture);
        assert_eq!(made.video_trim(0).end, Some(120));
        assert_eq!(made.name, "photo");

        let sound = new_timeline_of(&mut window, &wav);
        let made = newest(&window);
        assert!(made.is_sound_only(), "{made:?}");
        assert_eq!(made.audio.first().map(|track| track.asset.0), Some(sound));
        assert_eq!(made.name, "song");
        // The Project panel's right-click ▸ New ▸ Timeline on the sound's row does the same (it made an empty one).
        // (M6.1413: the new timeline is open in the Timeline Viewer, whose clip says the sound's name too: the row's.)
        let mut project = window.app.panel_bodies.iter();
        let project = project
            .find(|(panel, _)| *panel == crate::workspace::Panel::Project)
            .map(|(_, body)| *body)
            .unwrap();
        let mut row = window.shown.iter();
        let row = row
            .find(|(painted, rect)| painted == "song.wav" && project.contains(rect.center()))
            .map(|(_, rect)| rect.center())
            .unwrap();
        let _ = window.click_at(row, egui::PointerButton::Secondary);
        let _ = window.click(tl!("New"));
        let _ = window.click(tl!("Timeline"));
        assert_eq!(window.app.session.project.timelines.len(), 3);
        let made = newest(&window);
        assert!(made.is_sound_only(), "{made:?}");
        assert_eq!(made.audio.first().map(|track| track.asset.0), Some(sound));

        let _ = new_timeline_of(&mut window, &srt);
        let made = newest(&window);
        assert!(made.plays_nothing(), "{made:?}");
        assert_eq!(window.app.session.project.timelines.len(), 4);
        let problems = window.app.session.project.check();
        assert!(
            problems
                .iter()
                .all(|problem| problem.code != "unreadableFile"),
            "{problems:?}"
        );
    }
}
