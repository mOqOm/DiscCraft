//! M6.1424: slideshows in the Monitor, as Encore's shows and plays them (docs/encore-behavior.md 9.105): the Monitor follows
//! the viewer in front, the Timeline Viewer or the slideshow viewer. The pictures are the build's own drawing
//! (`disccraft_engine::ViewedShow`), made on the Monitor's loading and playing threads, never on the window's.

use std::sync::Arc;

use disccraft_engine::{Player, PlayerAudio, SlidePlace, ViewedShow};
use disccraft_project::TimelineId;

use crate::app::DiscCraftApp;
use crate::i18n::tlf;
use crate::workspace::Panel;

/// What the Monitor shows while no disc is previewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnMonitor {
    /// A timeline, at its playhead.
    Timeline(TimelineId),
    /// A slideshow, at its own.
    Show(u64),
}

/// The slideshow laid out for the Monitor, kept while it stays as it is.
pub(crate) struct KeptShow {
    id: u64,
    show: Arc<ViewedShow>,
    places: Vec<SlidePlace>,
}

/// Where a slideshow's playhead is kept (forgotten with its project, as a timeline's).
fn playhead_key(id: u64) -> egui::Id {
    crate::view_memory::key("slideshow_playhead").with(id)
}

/// The slide on screen at `now` among `places`.
pub(crate) fn slide_showing(places: &[SlidePlace], now: f64) -> Option<usize> {
    let starts: Vec<f64> = places.iter().map(|place| place.start).collect();
    crate::monitor::chapter_number(&starts, now)
        .checked_sub(1)
        .filter(|index| *index < places.len())
}

impl DiscCraftApp {
    /// What the Monitor shows: what the viewer in front shows; with both or neither of the Timeline Viewer and the
    /// slideshow viewer in front, the slideshow when one is chosen, else the timeline, else a slideshow.
    pub(crate) fn on_monitor(&self) -> Option<OnMonitor> {
        let timeline = self.viewer_timeline().map(OnMonitor::Timeline);
        let show = self
            .viewer_slideshow()
            .filter(|id| self.session.project.slideshows.contains_key(id))
            .map(OnMonitor::Show);
        let (timeline_front, show_front) = (
            self.panel_front(Panel::TimelineViewer),
            self.panel_front(Panel::SlideshowViewer),
        );
        let show_first = if timeline_front == show_front {
            matches!(self.selection, crate::app::Selection::Slideshow(_))
        } else {
            show_front
        };
        if show_first {
            show.or(timeline)
        } else {
            timeline.or(show)
        }
    }

    /// The playhead of what the Monitor shows, in seconds.
    pub(crate) fn monitor_playhead(&self, ctx: &egui::Context, on: OnMonitor) -> f64 {
        match on {
            OnMonitor::Timeline(id) => crate::timeline_view::playhead_seconds(ctx, id),
            OnMonitor::Show(id) => ctx
                .data(|data| data.get_temp::<f64>(playhead_key(id)))
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .unwrap_or(0.0),
        }
    }

    /// Puts the playhead of what the Monitor shows at `seconds`.
    pub(crate) fn set_monitor_playhead(&self, ctx: &egui::Context, on: OnMonitor, seconds: f64) {
        match on {
            OnMonitor::Timeline(id) => {
                crate::timeline_view::set_playhead_seconds(ctx, id, seconds);
            }
            OnMonitor::Show(id) => {
                let seconds = if seconds.is_finite() {
                    seconds.max(0.0)
                } else {
                    0.0
                };
                ctx.data_mut(|data| data.insert_temp(playhead_key(id), seconds));
            }
        }
    }

    /// The frame rate (numerator, denominator) the Monitor's times of `on` count: a slideshow's are the disc's, whose
    /// format it is made in.
    pub(crate) fn monitor_rate(&self, on: OnMonitor) -> (u32, u32) {
        let project = &self.session.project;
        match on {
            OnMonitor::Timeline(id) => crate::timeline_view::timecode_rate(project, id),
            OnMonitor::Show(_) => {
                let rate = disccraft_build::timecode_rate_without_video(project);
                (
                    u32::try_from(rate.num).unwrap_or(30_000),
                    u32::try_from(rate.den).unwrap_or(1001),
                )
            }
        }
    }

    /// How long what the Monitor shows plays, in seconds.
    pub(crate) fn monitor_seconds(&mut self, on: OnMonitor) -> f64 {
        match on {
            OnMonitor::Timeline(id) => self.timeline_seconds(id),
            OnMonitor::Show(id) => match self.viewed_show(id) {
                Some((show, _)) => show.seconds(),
                None => self.sound_only_show_seconds(id),
            },
        }
    }

    /// The chapter points of what the Monitor shows, in seconds: a slideshow's are its slides' first frames (as many as
    /// the disc has chapters).
    pub(crate) fn monitor_chapters(&mut self, on: OnMonitor) -> Vec<f64> {
        match on {
            OnMonitor::Timeline(id) => self
                .session
                .project
                .timeline(id)
                .map(|timeline| {
                    timeline
                        .chapters
                        .iter()
                        .map(|chapter| crate::timeline_view::ticks_to_seconds(chapter.time.0))
                        .collect()
                })
                .unwrap_or_default(),
            OnMonitor::Show(id) => {
                let most = self.session.project.most_chapters();
                self.viewed_show(id)
                    .map(|(_, places)| places.iter().take(most).map(|place| place.start).collect())
                    .unwrap_or_default()
            }
        }
    }

    /// Slideshow `id` laid out as its build draws it, and where its slides are; `None` for one that cannot be (no slides,
    /// a picture gone from the project). Kept while the show, its pictures' settings and the disc's stay as they are.
    pub(crate) fn viewed_show(&mut self, id: u64) -> Option<(Arc<ViewedShow>, Vec<SlidePlace>)> {
        let (lengths, black) = (self.slide_ticks(id), self.show_black_ticks(id));
        let project = &self.session.project;
        let lengths = lengths.into_iter().map(disccraft_project::Tick).collect();
        let lengths = (lengths, disccraft_project::Tick(black));
        let now = disccraft_engine::viewed_slideshow(project, project.slideshow(id)?, lengths).ok();
        let kept = match (self.kept_show.take(), now) {
            (Some(kept), Some(now)) if kept.id == id && *kept.show == now => kept,
            (_, Some(now)) => {
                self.forget_show_picture();
                KeptShow {
                    id,
                    places: now.places(),
                    show: Arc::new(now),
                }
            }
            (_, None) => return None,
        };
        let answer = (Arc::clone(&kept.show), kept.places.clone());
        self.kept_show = Some(kept);
        Some(answer)
    }

    /// The slideshow has changed, or one of its pictures: the Monitor draws it again (what it shows stays until then).
    pub(crate) fn forget_show_picture(&mut self) {
        self.monitor_wanted = None;
        if let Some((_, frame, _)) = self.monitor_frame.as_mut() {
            *frame = i64::MIN;
        }
    }

    /// The size the Monitor shows a slideshow at, in square pixels: the disc's frame.
    fn show_size(&self) -> (u32, u32) {
        let settings = &self.session.project.settings;
        match crate::preview_playback::disc_hd(settings) {
            // (1440 x 1080 is a 16:9 frame too.)
            Some((_, height, _, _)) => (height.saturating_mul(16) / 9, height),
            None => crate::preview_playback::sd_size(settings.widescreen, settings.standard),
        }
    }

    /// The picture of slideshow `id` at its playhead, and the time.
    pub(crate) fn show_frame(
        &mut self,
        ctx: &egui::Context,
        id: u64,
    ) -> Option<(egui::TextureHandle, String)> {
        let on = OnMonitor::Show(id);
        let seconds = self.monitor_playhead(ctx, on);
        let (num, den) = self.monitor_rate(on);
        let timecode = crate::timeline_view::timecode(seconds, num, den);
        let size = self.show_size();
        let Some((show, _)) = self.viewed_show(id) else {
            // A show without slides is black, as in Encore.
            let shape = if size.0.saturating_mul(3) > size.1.saturating_mul(4) {
                [16, 9]
            } else {
                [4, 3]
            };
            let black = ctx.load_texture(
                "monitor_gap_black",
                egui::ColorImage::filled(shape, crate::theme::PICTURE_BLACK),
                egui::TextureOptions::NEAREST,
            );
            self.monitor_note = None;
            return Some((black, timecode));
        };
        let fps = show.fps();
        // `as` saturates; the number is only a key.
        let key = (
            id,
            crate::monitor_controls::snap_to_frame(seconds, fps).mul_add(fps, 0.5) as i64,
        );
        if self.playback.is_some()
            && let Some((_, _, texture)) = &self.monitor_frame
        {
            return Some((texture.clone(), timecode));
        }
        if let Some((_, _, texture)) = self
            .monitor_frame
            .as_ref()
            .filter(|(of, frame, _)| (*of, *frame) == key)
        {
            return Some((texture.clone(), timecode));
        }
        let of = disccraft_engine::FrameOf::Show(show);
        let at = key.1 as f64 / fps;
        self.loaded_frame(ctx, (of, at, fps), key, size)
            .map(|texture| (texture, timecode))
    }

    /// Plays slideshow `id` from `from` seconds, with its sound.
    /// M6.1437: without slides, black with its sounds, as Encore's Monitor plays it.
    pub(crate) fn start_show_at(&mut self, ctx: &egui::Context, id: u64, from: f64) {
        let show = self.viewed_show(id).map(|(show, _)| show);
        let seconds = match &show {
            Some(show) => show.seconds(),
            None => self.sound_only_show_seconds(id),
        };
        if seconds <= 0.0 {
            return;
        }
        let Some(found) = self.session.project.slideshow(id) else {
            return;
        };
        let (looped, sounds) = (found.loop_audio, found.audio_list());
        let clips: Vec<(std::path::PathBuf, Option<f64>)> = sounds
            .into_iter()
            .filter_map(|asset| {
                let path = self
                    .session
                    .project
                    .assets
                    .get(&asset)?
                    .media_file()
                    .into_owned();
                Some((path, self.asset_seconds(asset)))
            })
            .collect();
        let parts = disccraft_engine::show_sound_parts(&clips, looped, from, seconds);
        self.show_monitor();
        self.set_monitor_playhead(ctx, OnMonitor::Show(id), from);
        let speed = self.playback_speed;
        // Without a clip, and faster than sound is played, it is silent.
        let first = parts.first().map(|part| part.path.clone());
        let device = match first
            .as_ref()
            .filter(|_| speed <= disccraft_engine::MAX_HEARD_SPEED)
        {
            Some(_) => self.sound_device(),
            None => None,
        };
        let audio = device
            .as_ref()
            .zip(first)
            .map(|(device, path)| PlayerAudio {
                path,
                rate: device.rate(),
                from: None,
                until: None,
                parts,
                stream: 0,
            });
        let size = self.playback_quality.size(self.show_size());
        let player = match show {
            Some(show) => Player::start_show(show, audio, from, size, speed),
            None => {
                let (num, den) = self.monitor_rate(OnMonitor::Show(id));
                let fps = f64::from(num) / f64::from(den.max(1));
                Player::start_black(audio, (from, seconds), fps, Some(size), speed)
            }
        };
        let sound = crate::playback::SoundOn::Now;
        self.begin_playback(OnMonitor::Show(id), (player, device, None, sound), from);
        // M6.1635: its sound ends with it, as in the preview; the output is kept for that to be heard when the playback ends
        // (`HeardOut`).
        if let Some(playback) = &self.playback {
            playback.sound_ends((seconds - from) / speed);
        }
        ctx.request_repaint();
    }

    /// How long slideshow `id` without slides plays: its sounds' frames as Encore counts them (M6.1661; 0 with slides,
    /// and while their length is not known).
    fn sound_only_show_seconds(&mut self, id: u64) -> f64 {
        let empty = self
            .session
            .project
            .slideshow(id)
            .is_some_and(|show| show.slides.is_empty());
        if empty {
            crate::timeline_view::ticks_to_seconds(self.slideshow_ticks(id))
        } else {
            0.0
        }
    }

    /// The output for a playback's sound; without one the status says so.
    pub(crate) fn sound_device(&mut self) -> Option<crate::audio_out::AudioDevice> {
        match crate::audio_out::AudioDevice::open_default() {
            Ok(device) => Some(device),
            Err(message) => {
                self.status = tlf!("Playing without sound: {message}", message = message);
                None
            }
        }
    }

    /// While slideshow `id` plays, the slide on screen is the one chosen in the slideshow viewer (as in Encore).
    pub(crate) fn follow_show(&mut self, id: u64, now: f64) {
        let showing = self
            .kept_show
            .as_ref()
            .filter(|kept| kept.id == id)
            .and_then(|kept| slide_showing(&kept.places, now));
        if let Some(index) = showing
            && self.slide_focus != Some((id, index))
        {
            self.choose_slides(id, index, &[index]);
        }
    }

    /// Slide `index` of show `id` was clicked in the slideshow viewer: the Monitor goes to where the transition into it
    /// ends, as Encore's does (M6.1437: and a playback goes on from there; M6.1740: however near that is to where it
    /// played, as for a slide moved).
    pub(crate) fn go_to_slide(&mut self, ctx: &egui::Context, id: u64, index: usize) {
        let place = self
            .viewed_show(id)
            .and_then(|(_, places)| places.get(index).copied());
        if let Some(place) = place {
            self.set_monitor_playhead(ctx, OnMonitor::Show(id), place.alone);
            self.note_playhead_put(OnMonitor::Show(id));
        }
    }

    /// M6.1437: slides of show `id`, the first of them `first`, were removed. While the show plays, that stops it, and the
    /// slide after them (the last one, when they were the last) is chosen and shown, as in Encore.
    pub(crate) fn slides_removed(&mut self, id: u64, first: usize) {
        if self.is_playing() && self.on_monitor() == Some(OnMonitor::Show(id)) {
            self.slide_to_show = Some((id, first));
        }
    }

    /// The slide of show `id` that [`Self::slides_removed`] told of; without slides the playhead goes to the start.
    pub(crate) fn show_slide_after_removal(&mut self, ctx: &egui::Context, id: u64, first: usize) {
        let count = self
            .session
            .project
            .slideshow(id)
            .map_or(0, |show| show.slides.len());
        match count.checked_sub(1) {
            Some(last) => {
                let slide = first.min(last);
                self.choose_slides(id, slide, &[slide]);
                self.go_to_slide(ctx, id, slide);
            }
            None => self.set_monitor_playhead(ctx, OnMonitor::Show(id), 0.0),
        }
    }

    /// The subtitle of the slide of show `id` that is on screen (Create Subtitle), as the build draws it.
    pub(crate) fn monitor_slide_subtitle(
        &mut self,
        ctx: &egui::Context,
        id: u64,
    ) -> Option<crate::subtitles::ShownSubtitle> {
        let now = self.monitor_playhead(ctx, OnMonitor::Show(id));
        let (show, places) = self.viewed_show(id)?;
        let slide = slide_showing(&places, now)?;
        // M6.1430: none over the black after the last slide.
        let half = 0.5 / show.fps();
        if places.get(slide)?.end <= now + half && slide.saturating_add(1) == places.len() {
            return None;
        }
        self.slide_subtitle_of(id, slide)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use std::path::Path;
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::{OnMonitor, slide_showing};
    use crate::app::Selection;
    use crate::ui_test::Window;
    use crate::workspace::Panel;

    const SECOND: i64 = 254_016_000_000;

    /// A picture of one colour.
    fn picture(path: &Path, colour: [u8; 3]) {
        let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 64, 48);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&colour.repeat(64 * 48)).unwrap();
    }

    /// A window with a show of a red, a green and a blue slide of `seconds` each, a dissolve of `dissolve` seconds (0: none)
    /// between them, chosen in the slideshow viewer.
    fn show_of_three(dir: &Path, seconds: i64, dissolve: f64) -> (Window, u64) {
        let mut window = Window::new();
        window.keep_pictures();
        let show = window.run("slideshow.create", json!({}))["slideshow"]
            .as_u64()
            .unwrap();
        let colours = [
            ("red", [220, 0, 0]),
            ("green", [0, 220, 0]),
            ("blue", [0, 0, 220]),
        ];
        for (name, colour) in colours {
            let path = dir.join(format!("{name}.png"));
            picture(&path, colour);
            let project = &mut window.app.session.project;
            let asset = project.add_asset(&path).unwrap();
            let length = disccraft_project::Tick(seconds * SECOND);
            project.add_slide(show, asset, length).unwrap();
        }
        let transition = if dissolve > 0.0 {
            json!({ "slideshow": show, "kind": "crossDissolve", "seconds": dissolve })
        } else {
            json!({ "slideshow": show, "kind": "none" })
        };
        let _ = window.run("slideshow.setTransition", transition);
        window.app.select(Selection::Slideshow(show));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        (window, show)
    }

    /// Adds `seconds` of silence to the sounds of `show`, whose length is known then: its asset.
    fn add_quiet_sound(
        window: &mut Window,
        show: u64,
        dir: &Path,
        seconds: u32,
    ) -> disccraft_project::AssetId {
        let sound = dir.join("sound.wav");
        let mut wav = b"RIFF".to_vec();
        let bytes = seconds * 16_000;
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(8_000_u32.to_le_bytes());
        wav.extend(16_000_u32.to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        std::fs::write(&sound, wav).unwrap();
        let project = &mut window.app.session.project;
        let sound = project.add_asset(&sound).unwrap();
        project.add_slideshow_audio(show, sound).unwrap();
        let started = Instant::now();
        while window.app.asset_seconds(sound).is_none() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        sound
    }

    /// The Monitor's picture is that of its playhead: waits for it, and gives its middle.
    fn middle(window: &mut Window) -> [u8; 3] {
        let started = Instant::now();
        loop {
            let _ = window.pass(Vec::new());
            if window.app.monitor_wanted.is_none()
                && !window.app.monitor_loader.busy()
                && let Some((_, frame, texture)) = &window.app.monitor_frame
                && *frame != i64::MIN
            {
                let texture = texture.clone();
                return window.middle_of(&texture);
            }
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "no picture: {:?}",
                window.app.monitor_note
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn at(window: &Window, show: u64) -> f64 {
        window
            .app
            .monitor_playhead(&window.ctx, OnMonitor::Show(show))
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.04
    }

    #[test]
    fn the_slide_showing_is_the_last_one_begun() {
        let place = |start| disccraft_engine::SlidePlace {
            start,
            alone: start,
            end: start + 6.0,
        };
        let places = [place(0.0), place(6.0), place(12.0)];
        assert_eq!(slide_showing(&places, 0.0), Some(0));
        assert_eq!(slide_showing(&places, 5.9), Some(0));
        assert_eq!(slide_showing(&places, 6.0), Some(1));
        assert_eq!(slide_showing(&places, 99.0), Some(2));
        assert_eq!(slide_showing(&[], 0.0), None);
    }

    /// M6.1424: the Monitor shows the slideshow's picture at its playhead, transitions too, and its time; a click on a slide
    /// goes to where the transition into it ends; the chapter keys and the arrows go from slide to slide and frame to
    /// frame, past the last slide to the first.
    #[test]
    fn the_monitor_shows_a_slideshow() {
        let dir = disccraft_test_support::TempDir::new("monitor-show").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 2.0);
        assert_eq!(window.app.on_monitor(), Some(OnMonitor::Show(show)));
        let [red, green, blue] = middle(&mut window);
        assert!(red > 180 && green < 40 && blue < 40, "{red} {green} {blue}");
        // The end of the transition into the second slide.
        let ctx = window.ctx.clone();
        window.app.go_to_slide(&ctx, show, 1);
        assert!(near(at(&window, show), 7.0), "{}", at(&window, show));
        let [red, green, blue] = middle(&mut window);
        assert!(red < 40 && green > 180 && blue < 40, "{red} {green} {blue}");
        let time = window.app.show_frame(&ctx, show).unwrap().1;
        assert_eq!(time, "00;00;07;00");
        // Half way through it, half of each.
        window
            .app
            .set_monitor_playhead(&ctx, OnMonitor::Show(show), 180.0 * 1001.0 / 30_000.0);
        let [red, green, _] = middle(&mut window);
        assert!(
            (80..150).contains(&red) && (80..150).contains(&green),
            "{red} {green}"
        );
        let points = window.app.monitor_chapters(OnMonitor::Show(show));
        assert_eq!(points.len(), 3);
        assert!(near(points[1], 6.0) && near(points[2], 12.0), "{points:?}");
        // The keys of the Monitor.
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        assert!(near(
            window.app.monitor_seconds(OnMonitor::Show(show)),
            18.0
        ));
        // The next chapter's button: the third slide, and after it the first.
        let next = crate::i18n::tl!("Next Chapter");
        window.ctx.enable_accesskit();
        let _ = window.settle();
        window.ask(next, egui::accesskit::Action::Click);
        let _ = window.settle();
        assert!(near(at(&window, show), 12.0), "{}", at(&window, show));
        window.ask(next, egui::accesskit::Action::Click);
        let _ = window.settle();
        assert!(near(at(&window, show), 0.0), "{}", at(&window, show));
    }

    /// M6.1749, as Encore CS6's Monitor (docs/encore-behavior.md 9.162): → and Page Down go to the next slide, ← and Page Up
    /// to the one before, End to the last one, each where the transition into it ends (as a click on it); nowhere from the
    /// last forward and the first back; from the slide at the playhead, past the show's end from the one chosen. Home goes
    /// to the start. Step Forward steps past the end; with Alt the playhead stays, and the show stops playing. (The arrows
    /// stepped a frame, End went to the end, Page Up and Page Down to the slides' first frames and the end, Step Forward
    /// stopped at the end, and with Alt stepped a frame.)
    #[test]
    fn the_keys_go_from_slide_to_slide() {
        use egui::Key;
        let dir = disccraft_test_support::TempDir::new("monitor-show-keys").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 2.0);
        let on = OnMonitor::Show(show);
        let ctx = window.ctx.clone();
        window.ctx.enable_accesskit();
        window.app.show_panel(Panel::Monitor);
        let _ = window.settle();
        let frame = 1001.0 / 30_000.0;
        let frames = |window: &Window| (at(window, show) / frame).round();
        let key = |window: &mut Window, key: Key| {
            let _ = window.press(key, egui::Modifiers::NONE);
            frames(window)
        };
        let put = |window: &mut Window, frames: f64| {
            window.app.set_monitor_playhead(&ctx, on, frames * frame);
            let _ = window.settle();
        };
        // The second slide alone from 7;00 (210), the third from 13;00 (390).
        let walk = [
            Key::ArrowRight,
            Key::ArrowRight,
            Key::ArrowRight,
            Key::Home,
            Key::End,
            Key::ArrowLeft,
            Key::PageDown,
            Key::PageDown,
            Key::PageUp,
            Key::ArrowLeft,
            Key::ArrowLeft,
        ]
        .map(|pressed| key(&mut window, pressed));
        assert_eq!(
            walk,
            [
                210.0, 390.0, 390.0, 0.0, 390.0, 210.0, 390.0, 390.0, 210.0, 0.0, 0.0
            ]
        );
        assert_eq!(window.app.slide_focus, Some((show, 0)));
        // From inside the slides (5;00, 7;15, 15;00) and past the end (20;00), after the slide chosen by the key before.
        let from = |window: &mut Window, place: f64, pressed: Key| {
            put(window, place);
            key(window, pressed)
        };
        let went = [
            from(&mut window, 150.0, Key::ArrowRight),
            from(&mut window, 150.0, Key::ArrowLeft),
            from(&mut window, 225.0, Key::ArrowLeft),
            from(&mut window, 450.0, Key::ArrowRight),
            from(&mut window, 450.0, Key::End),
            from(&mut window, 600.0, Key::PageUp),
            from(&mut window, 600.0, Key::ArrowRight),
            from(&mut window, 600.0, Key::PageDown),
            from(&mut window, 600.0, Key::ArrowLeft),
        ];
        assert_eq!(
            went,
            [210.0, 150.0, 0.0, 450.0, 390.0, 210.0, 390.0, 600.0, 210.0]
        );
        // The Monitor's Step Forward at the end, and with Alt in the show, still and playing.
        let click = |window: &mut Window, name: &str, keys: egui::Modifiers| {
            let (_, node) = window
                .told()
                .iter()
                .rev()
                .find(|(_, node)| node.label() == Some(name))
                .unwrap_or_else(|| panic!("no {name:?}"));
            let b = node.bounds().unwrap();
            let middle = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
            let _ = window.click_with_keys(middle, keys);
            frames(window)
        };
        let forward = crate::i18n::tl!("Step Forward - Hold Alt for next GOP");
        let end = (window.app.monitor_seconds(on) / frame).round();
        put(&mut window, end);
        assert_eq!(
            click(&mut window, forward, egui::Modifiers::NONE),
            end + 1.0
        );
        put(&mut window, 90.0);
        assert_eq!(click(&mut window, forward, egui::Modifiers::ALT), 90.0);
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        let _ = click(&mut window, forward, egui::Modifiers::ALT);
        assert!(!window.app.is_playing(), "it stops");
    }

    /// M6.1424: a changed slideshow is drawn anew where it is.
    #[test]
    fn a_changed_slideshow_is_shown_as_it_is_now() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-changed").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 0.0);
        assert!(middle(&mut window)[0] > 180);
        let _ = window.run(
            "slideshow.removeSlide",
            json!({ "slideshow": show, "slide": 0 }),
        );
        let [red, green, _] = middle(&mut window);
        assert!(red < 40 && green > 180, "{red} {green}");
    }

    /// M6.1424: played to its end: the playhead goes along, the slide on screen is the one chosen in the viewer, and it
    /// stops at the end. The time stops the playback when it is moved by hand.
    #[test]
    fn a_slideshow_plays_in_the_monitor() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-plays").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 1, 0.0);
        let _ = middle(&mut window);
        let ctx = window.ctx.clone();
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        let (started, mut seen) = (Instant::now(), Vec::new());
        while window.app.is_playing() {
            let _ = window.pass(Vec::new());
            if let Some((_, slide)) = window.app.slide_focus
                && seen.last() != Some(&slide)
            {
                seen.push(slide);
            }
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        // (On a busy computer pictures are left out, never put out of order.)
        assert!(seen.is_sorted() && seen.last() == Some(&2), "{seen:?}");
        assert!(at(&window, show) > 2.0, "{}", at(&window, show));
        // Again from the start, and moved: it plays on from there (M6.1437, as in Encore; it stopped).
        window
            .app
            .set_monitor_playhead(&ctx, OnMonitor::Show(show), 0.0);
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        window.app.go_to_slide(&ctx, show, 2);
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        assert!(at(&window, show) >= 2.0, "{}", at(&window, show));
        window.app.stop_playback();
    }

    /// M6.1443: when the playback stops, the picture that was asked for before it began is not shown (it came up for a pass:
    /// seen in the real window, when a slide was deleted while the show played).
    #[test]
    fn a_picture_from_before_the_playback_does_not_come_up_when_it_stops() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-stale").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 60, 0.0);
        let _ = middle(&mut window);
        let (ctx, on) = (window.ctx.clone(), OnMonitor::Show(show));
        // The red slide's picture at another time is asked for, and made; the show plays from the green one before a pass
        // takes it.
        window.app.set_monitor_playhead(&ctx, on, 10.0);
        let _ = window.pass(Vec::new());
        let started = Instant::now();
        while window.app.monitor_loader.busy() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(2));
        }
        window.app.set_monitor_playhead(&ctx, on, 70.0);
        window.app.toggle_playback(&ctx);
        let shown = |window: &mut Window| {
            let texture = window.app.monitor_frame.as_ref().unwrap().2.clone();
            window.middle_of(&texture)
        };
        while shown(&mut window)[1] < 180 {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(2));
        }
        window.app.stop_playback();
        window.app.go_to_slide(&ctx, show, 2);
        // Green until the blue slide's picture is there, never red.
        while shown(&mut window)[2] < 180 {
            assert!(shown(&mut window)[0] < 180, "the picture from before");
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
        }
    }

    /// M6.1427: played to its end, Play plays it again from the start (it played its last frame again and stopped: the
    /// last frame's time is one frame before the end, and the subtraction that tells it came out a little larger).
    #[test]
    fn a_slideshow_played_to_its_end_plays_again_from_the_start() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-again").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 1, 0.0);
        // A fourth slide: 120 frames, whose last one's time is one of those (as 360 of a show of 12 seconds).
        let project = &mut window.app.session.project;
        let red = project.slideshow(show).unwrap().slides[0].asset;
        project
            .add_slide(show, red, disccraft_project::Tick(SECOND))
            .unwrap();
        let _ = middle(&mut window);
        let ctx = window.ctx.clone();
        assert!(near(
            window.app.monitor_seconds(OnMonitor::Show(show)),
            4.004
        ));
        window.app.toggle_playback(&ctx);
        let started = Instant::now();
        while window.app.is_playing() {
            let _ = window.pass(Vec::new());
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let end = at(&window, show);
        assert!(end > 3.9, "{end}");
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        assert!(
            near(at(&window, show), 0.0),
            "{end} -> {}",
            at(&window, show)
        );
    }

    /// M6.1430: with sound of 20 s under 18 s of slides, the show is as long as the sound's whole frames (19;29, as Encore's
    /// Monitor and its Project panel say), black after the last slide, which stays the last chapter; its subtitle ends with
    /// it.
    #[test]
    fn a_slideshow_is_as_long_as_its_sound() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-black").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 0.0);
        let _ = add_quiet_sound(&mut window, show, dir.path(), 20);
        let _ = window.run(
            "slideshow.setSlideSubtitle",
            json!({ "slideshow": show, "slide": 2, "on": true }),
        );
        let frame = 1001.0 / 30_000.0;
        let on = OnMonitor::Show(show);
        assert!(near(window.app.monitor_seconds(on), 599.0 * frame));
        let ticks = window.app.slideshow_ticks(show) as f64 / SECOND as f64;
        assert!(near(ticks, 599.0 * frame), "{ticks}");
        assert_eq!(window.app.monitor_chapters(on).len(), 3);
        let ctx = window.ctx.clone();
        window.app.set_monitor_playhead(&ctx, on, 530.0 * frame);
        assert!(middle(&mut window)[2] > 180);
        assert!(window.app.monitor_slide_subtitle(&ctx, show).is_some());
        window.app.set_monitor_playhead(&ctx, on, 545.0 * frame);
        assert_eq!(middle(&mut window), [0, 0, 0]);
        assert!(window.app.monitor_slide_subtitle(&ctx, show).is_none());
    }

    /// M6.1740, as in Encore CS6's Monitor (docs/encore-behavior.md 9.105): a click on the slide that plays, just after
    /// where its transition ends, plays on from there however near that is. (Within a quarter of a second of where it
    /// played, the playback went on from where it played.)
    #[test]
    fn a_click_on_the_slide_that_plays_plays_on_from_its_start() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-clicked").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 2.0);
        let on = OnMonitor::Show(show);
        let ctx = window.ctx.clone();
        window.app.set_monitor_playhead(&ctx, on, 7.15);
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        let began = window.app.playback_from();
        assert!(
            began.is_some_and(|began| near(began, 7.15)),
            "from {began:?}"
        );
        // The second slide, alone from 7 s.
        window.app.go_to_slide(&ctx, show, 1);
        let put = at(&window, show);
        assert!(near(put, 7.0), "to {put}");
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        let began = window.app.playback_from();
        assert!(
            began.is_some_and(|began| (began - put).abs() < 1e-9),
            "it plays from {began:?}, put at {put}"
        );
    }

    /// M6.1437: edits of a show that plays, as in Encore's Monitor: slides taken away, or put back by an undo, stop it (the
    /// slide after those taken away is chosen and shown), and another order and other options go on. It played on what was
    /// there when it began, whatever was changed.
    #[test]
    fn a_slideshow_edited_while_it_plays() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-edited").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 60, 0.0);
        let on = OnMonitor::Show(show);
        let ctx = window.ctx.clone();
        let play = |window: &mut Window, from: f64| {
            window.app.stop_playback();
            window.app.set_monitor_playhead(&ctx, on, from);
            window.app.toggle_playback(&ctx);
            let _ = window.pass(Vec::new());
            assert!(window.app.is_playing());
        };
        // The second slide, which is on screen, is taken away: the third is chosen and shown.
        play(&mut window, 70.0);
        window.app.choose_slides(show, 1, &[1]);
        window.app.remove_chosen_slides();
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        assert_eq!(window.app.slide_focus, Some((show, 1)));
        assert!(
            near(at(&window, show), 1_798.0 * 1_001.0 / 30_000.0),
            "{}",
            at(&window, show)
        );
        assert!(middle(&mut window)[2] > 180);
        // Undone while it plays: it stops where it is. M6.1664: once its first picture is shown, which is that of frame
        // 299 (from 9.977 s), whose time the playhead takes; the test went by 10 s, and failed when the picture was
        // there in the first pass.
        play(&mut window, 10.0);
        let started = Instant::now();
        while at(&window, show) == 10.0 {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            assert!(window.app.is_playing());
            std::thread::sleep(Duration::from_millis(5));
            let _ = window.pass(Vec::new());
        }
        let here = at(&window, show);
        window.app.undo();
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        assert_eq!(at(&window, show), here);
        assert!((299.0 * 1_001.0 / 30_000.0..60.0).contains(&here), "{here}");
        // Another order, and Loop Audio: it goes on.
        play(&mut window, 10.0);
        let _ = window.run(
            "slideshow.moveSlides",
            json!({ "slideshow": show, "slides": [2], "before": 0 }),
        );
        let went = Instant::now();
        window.app.go_to_slide(&ctx, show, 0);
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        // M6.1738: from the first slide's start, as far on as the time since at the most (it was to be under 10 s, whatever
        // the time).
        let (here, since) = (at(&window, show), went.elapsed().as_secs_f64());
        assert!(here < since + 0.1, "{here}, {since:.3} s after");
        let started = Instant::now();
        while window
            .app
            .monitor_frame
            .as_ref()
            .is_none_or(|(_, _, texture)| {
                texture.name() != "monitor_frame" || window.middle_of(texture)[2] < 180
            })
        {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let _ = window.pass(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = window.run(
            "slideshow.setAudioOptions",
            json!({ "slideshow": show, "loop": true }),
        );
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing());
        // The last slide, then all of them: the slide before it, then black at the start.
        play(&mut window, 130.0);
        window.app.choose_slides(show, 2, &[2]);
        window.app.remove_chosen_slides();
        let _ = window.pass(Vec::new());
        assert_eq!(window.app.slide_focus, Some((show, 1)));
        play(&mut window, 10.0);
        window.app.choose_slides(show, 0, &[0, 1]);
        window.app.remove_chosen_slides();
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        assert!(near(at(&window, show), 0.0));
    }

    /// M6.1437: a slideshow without slides, as in Encore: Play goes one frame on and stops there, and with a sound it plays
    /// the sound over black to its end, which is the show's length. It did nothing.
    #[test]
    fn a_slideshow_without_slides_plays_black() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-empty").unwrap();
        let mut window = Window::new();
        window.keep_pictures();
        let show = window.run("slideshow.create", json!({}))["slideshow"]
            .as_u64()
            .unwrap();
        window.app.select(Selection::Slideshow(show));
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        let ctx = window.ctx.clone();
        let frame = 1001.0 / 30_000.0;
        for _ in 0..2 {
            window.app.toggle_playback(&ctx);
            let _ = window.pass(Vec::new());
            assert!(!window.app.is_playing());
            assert!((at(&window, show) - frame).abs() < 1e-6);
        }
        let _ = add_quiet_sound(&mut window, show, dir.path(), 1);
        // (A second is 29.97 frames.)
        let on = OnMonitor::Show(show);
        assert!(near(window.app.monitor_seconds(on), 29.0 * frame));
        window.app.set_monitor_playhead(&ctx, on, 0.0);
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        let started = Instant::now();
        while window.app.is_playing() {
            let _ = window.pass(Vec::new());
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(at(&window, show) > 27.0 * frame, "{}", at(&window, show));
        let shown = window.app.monitor_frame.as_ref().unwrap().2.clone();
        assert_eq!(window.middle_of(&shown), [0, 0, 0]);
    }

    /// M6.1473: the Monitor shows the subtitle of the slide on screen (Create Subtitle), as the build draws it: from where
    /// that slide begins to where the next does, and none over the black that a longer sound leaves after the last slide.
    /// Its times count the disc's frames (PAL: 25 a second, `00:00:07:00`), and its chapter points are a title's at
    /// most (a DVD's 99 of 100 slides).
    #[test]
    fn the_monitor_shows_the_subtitle_of_the_slide_on_screen() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-subtitle").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 0.0);
        let on = OnMonitor::Show(show);
        let ctx = window.ctx.clone();
        for slide in [1, 2] {
            let _ = window.run(
                "slideshow.setSlideSubtitle",
                json!({ "slideshow": show, "slide": slide, "on": true }),
            );
        }
        let subtitle_at = |window: &mut Window, seconds: f64| {
            window.app.set_monitor_playhead(&ctx, on, seconds);
            window.app.monitor_slide_subtitle(&ctx, show).map(|shown| {
                shown
                    .cues
                    .iter()
                    .map(|cue| cue.text.clone())
                    .collect::<Vec<_>>()
            })
        };
        // (A slide of 6 s is 180 frames of 29.97 a second: 6.006 s.)
        assert_eq!(
            subtitle_at(&mut window, 3.0),
            None,
            "the first slide has none"
        );
        assert_eq!(
            subtitle_at(&mut window, 6.0),
            None,
            "the first slide is on until 6.006 s"
        );
        assert_eq!(
            subtitle_at(&mut window, 6.01),
            Some(vec!["green".to_owned()])
        );
        assert_eq!(
            subtitle_at(&mut window, 12.0),
            Some(vec!["green".to_owned()])
        );
        assert_eq!(
            subtitle_at(&mut window, 12.02),
            Some(vec!["blue".to_owned()])
        );
        // A sound of 25 s: black after the last slide, without its subtitle.
        let _ = add_quiet_sound(&mut window, show, dir.path(), 25);
        assert!(
            near(window.app.monitor_seconds(on), 25.0),
            "{}",
            window.app.monitor_seconds(on)
        );
        assert_eq!(
            subtitle_at(&mut window, 17.0),
            Some(vec!["blue".to_owned()])
        );
        assert_eq!(
            subtitle_at(&mut window, 20.0),
            None,
            "over the black after the last slide"
        );
        // A hostile playhead is the start.
        window.app.set_monitor_playhead(&ctx, on, f64::NAN);
        assert_eq!(at(&window, show), 0.0);
        window.app.set_monitor_playhead(&ctx, on, -3.0);
        assert_eq!(at(&window, show), 0.0);
        // PAL: the disc's frames.
        let _ = window.run("disc.setStandard", json!({ "standard": "pal" }));
        assert_eq!(window.app.monitor_rate(on), (25, 1));
        window.app.set_monitor_playhead(&ctx, on, 7.0);
        let time = window.app.show_frame(&ctx, show).unwrap().1;
        assert_eq!(time, "00:00:07:00");
        // A DVD title has 99 chapters at most: of 100 slides, the first 99 are chapter points.
        let project = &mut window.app.session.project;
        let asset = project.slideshow(show).unwrap().slides[0].asset;
        for _ in 3..100 {
            project
                .add_slide(show, asset, disccraft_project::Tick(SECOND))
                .unwrap();
        }
        let points = window.app.monitor_chapters(on);
        assert_eq!(points.len(), 99, "{points:?}");
        assert!(
            points.windows(2).all(|pair| pair[0] < pair[1]),
            "{points:?}"
        );
    }

    /// M6.1424: with a timeline too, the Monitor follows the viewer in front.
    #[test]
    fn the_monitor_follows_the_viewer_in_front() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-front").unwrap();
        let (mut window, show) = show_of_three(dir.path(), 6, 0.0);
        let timeline = window.timeline_with_video();
        window
            .app
            .select(Selection::Timeline(disccraft_project::TimelineId(timeline)));
        window.app.show_panel(Panel::TimelineViewer);
        let _ = window.settle();
        assert_eq!(
            window.app.on_monitor(),
            Some(OnMonitor::Timeline(disccraft_project::TimelineId(timeline)))
        );
        window.app.show_panel(Panel::SlideshowViewer);
        let _ = window.settle();
        assert_eq!(window.app.on_monitor(), Some(OnMonitor::Show(show)));
    }
}
