//! タイムライン ▸ 字幕の読み込み ▸ FAB 画像スクリプト… / 画像スクリプト…（Encore と同じ）: スクリプトを選び（FAB は
//! 絵のフォルダーも）、1 枚目の絵の上でスポイトを使って 背景 / 塗り（カラー 1）/ 輪郭（カラー 2）の色を決め
//! （Encore の「カラーをマップ」）、タイムコードを 絶対 / 相対 から選んで、字幕トラックの追加ダイアログへ進む。
//! 色は Encore と同じく、最初は 背景 白 / 塗り 赤 / 輪郭 黒 で、そのあとは OK で決めた色から始まる（アプリを閉じるまで。
//! M6.1299）。読み込みは engine の `subtitle.readImageScript` / `subtitle.importImageScript`。

use crate::widgets::{CraftTips as _, CraftWidgets as _};
use std::path::{Path, PathBuf};

use crate::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::track_dialog::TrackKind;

use crate::file_dialogs::{Then, ask};
use craft_dialogs::FileDialog;
use disccraft_project::{AssetId, ImageCueColors, TimelineId};
use serde_json::{Map, Value, json};

/// The largest the picture is shown in the dialog, points.
const SHOWN: egui::Vec2 = egui::vec2(360.0, 240.0);

/// Which colour a click on the picture picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Background,
    Fill,
    Outline,
}

/// The first picture of the script: its pixels (to pick from) and as shown.
pub(crate) struct Picture {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    texture: egui::TextureHandle,
}

/// An image script being imported: what was read of it, and the choices of the dialog.
pub(crate) struct ImageScriptImport {
    timeline: TimelineId,
    path: PathBuf,
    fab: bool,
    folder: Option<PathBuf>,
    cues: u64,
    missing: Vec<String>,
    missing_count: u64,
    /// M6.1268: the pictures of subtitles that start before the one before them ends (Encore asks to skip them).
    overlapping: Vec<String>,
    overlapping_count: u64,
    picture: Option<Picture>,
    colors: ImageCueColors,
    pick: Pick,
    relative: bool,
    offset: String,
    /// The picture as the subtitle will be drawn, and the colours it was made with.
    preview: Option<(ImageCueColors, egui::TextureHandle)>,
}

impl ImageScriptImport {
    fn color_mut(&mut self, pick: Pick) -> &mut [u8; 3] {
        match pick {
            Pick::Background => &mut self.colors.background,
            Pick::Fill => &mut self.colors.fill,
            Pick::Outline => &mut self.colors.outline,
        }
    }
}

/// `#rrggbb`.
fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

/// A Relative offset typed as a timecode (`-` in front moves the subtitles earlier), in ticks.
fn parse_offset(text: &str, settings: &disccraft_project::DiscSettings) -> Option<i64> {
    let text = text.trim();
    let (sign, timecode) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest.trim()),
        None => (1, text),
    };
    disccraft_project::parse_time(timecode, settings)
        .ok()
        .map(|tick| tick.0.saturating_mul(sign))
}

/// Where a click at `at` over a picture shown in `rect` falls in its pixels.
fn pixel_at(
    rect: egui::Rect,
    at: egui::Pos2,
    (width, height): (usize, usize),
) -> Option<(usize, usize)> {
    if !rect.contains(at) || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    // `as` saturates; the position is inside the picture.
    let x = ((at.x - rect.min.x) / rect.width() * width as f32) as usize;
    let y = ((at.y - rect.min.y) / rect.height() * height as f32) as usize;
    Some((
        x.min(width.saturating_sub(1)),
        y.min(height.saturating_sub(1)),
    ))
}

impl DiscCraftApp {
    /// タイムライン ▸ 字幕の読み込み ▸ FAB 画像スクリプト… (`fab`) / 画像スクリプト…: スクリプト（FAB は絵の
    /// フォルダーも）を選んで読み、カラーをマップのダイアログを開く。
    pub(crate) fn import_image_script(&mut self, fab: bool) {
        let Some(timeline) = self.selected_timeline() else {
            self.status = tl!("Select a timeline first").to_string();
            return;
        };
        let title = if fab {
            tl!("FAB Image Script")
        } else {
            tl!("Image Script")
        };
        ask(
            FileDialog::open().title(title).filter(title, &["txt"]),
            Then::ImageScript { timeline, fab },
        );
    }

    /// The image script chosen: a FAB script names no folder, so (as Encore does) the folder its pictures are in is
    /// asked for next; another is read now.
    pub(crate) fn image_script_chosen(
        &mut self,
        ctx: &egui::Context,
        timeline: TimelineId,
        fab: bool,
        path: PathBuf,
    ) {
        if fab {
            let mut dialog = FileDialog::folder().title(tl!("Folder of the Pictures"));
            if let Some(start) = path.parent() {
                dialog = dialog.directory(start);
            }
            ask(
                dialog,
                Then::ImageScriptFolder {
                    timeline,
                    script: path,
                },
            );
            return;
        }
        self.read_image_script(ctx, timeline, path, None);
    }

    /// Reads the image script `path` (a FAB script with the `folder` of its pictures) and opens the Map Colors
    /// dialog.
    pub(crate) fn read_image_script(
        &mut self,
        ctx: &egui::Context,
        timeline: TimelineId,
        path: PathBuf,
        folder: Option<PathBuf>,
    ) {
        let fab = folder.is_some();
        let mut params = Map::new();
        params.insert("path".to_owned(), json!(path.to_string_lossy()));
        params.insert("fab".to_owned(), json!(fab));
        if let Some(folder) = &folder {
            params.insert("folder".to_owned(), json!(folder.to_string_lossy()));
        }
        let Some(read) = self.run_query("subtitle.readImageScript", Value::Object(params)) else {
            return;
        };
        // M6.1299: as in Encore, Encore's first colours, then those last confirmed with OK in this run of the app.
        let colors = self.image_script_colors;
        let picture = read
            .get("first")
            .and_then(Value::as_str)
            .and_then(|first| disccraft_menu::subtitle::load_picture(Path::new(first)).ok())
            .and_then(|(width, height, rgba)| {
                let (width, height) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
                let shown = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                let texture =
                    ctx.load_texture("image-script-picture", shown, egui::TextureOptions::NEAREST);
                Some(Picture {
                    width,
                    height,
                    rgba,
                    texture,
                })
            });
        let count = |key: &str| read.get(key).and_then(Value::as_u64).unwrap_or(0);
        let names = |key: &str| -> Vec<String> {
            read.get(key)
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.image_script_import = Some(ImageScriptImport {
            timeline,
            path,
            fab,
            folder,
            cues: count("cues"),
            missing: names("missing"),
            missing_count: count("missingCount"),
            overlapping: names("overlapping"),
            overlapping_count: count("overlappingCount"),
            picture,
            colors,
            pick: Pick::Fill,
            relative: false,
            offset: "00;00;00;00".to_owned(),
            preview: None,
        });
    }

    /// カラーをマップのダイアログ（画像スクリプトの読み込み中だけ）。OK で読み込み、字幕トラックの追加へ進む。
    pub(crate) fn image_script_window(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let Some(mut dialog) = self.image_script_import.take() else {
            return;
        };
        let group = self
            .session
            .project
            .timeline_subtitle_colors(dialog.timeline)
            .group(0);
        let (fill, stroke, antialias) = (
            crate::monitor::subtitle_color(group.fill),
            crate::monitor::subtitle_color(group.stroke),
            crate::monitor::subtitle_color(group.antialias_color()),
        );
        // The picture as the subtitle will be drawn, made again when a colour changes (M6.1359: what is nearest
        // Encore's fourth colour, pure blue, in the anti-alias colour).
        if dialog.preview.as_ref().map(|(colors, _)| *colors) != Some(dialog.colors)
            && let Some(picture) = &dialog.picture
        {
            let pixels = picture
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| {
                    match disccraft_menu::subtitle::image_pixel_value(pixel, &dialog.colors) {
                        1 => fill,
                        2 => stroke,
                        3 => antialias,
                        _ => egui::Color32::TRANSPARENT,
                    }
                })
                .collect();
            let image = egui::ColorImage::new([picture.width, picture.height], pixels);
            let texture =
                ctx.load_texture("image-script-preview", image, egui::TextureOptions::NEAREST);
            dialog.preview = Some((dialog.colors, texture));
        }
        let offset = parse_offset(&dialog.offset, &self.session.project.settings);
        // M6.1268: subtitles whose picture is not found, or that overlap the one before, are left out (Encore asks
        // Skip, Skip All or Cancel for each); OK needs one that is not.
        let left_out = dialog
            .missing_count
            .saturating_add(dialog.overlapping_count);
        let ready = dialog.cues > left_out && (!dialog.relative || offset.is_some());
        let answer = crate::widgets::dialog("image_script_map_colors", tl!("Map Colors"))
            .button_if(tl!("OK"), craft_ui::sections::DialogRole::Accept, ready)
            .button(tl!("Cancel"), craft_ui::sections::DialogRole::Cancel)
            .show(ui, |ui| {
                let name = dialog
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(tlf!("{file}: {n} subtitles", file = name, n = dialog.cues));
                // Warnings, as Encore's (its prompt has a warning sign): OK leaves them out.
                if dialog.missing_count > 0 {
                    crate::theme::status_label(
                        ui,
                        crate::theme::Status::Warning,
                        tlf!(
                            "{n} pictures are not found, such as {path}",
                            n = dialog.missing_count,
                            path = dialog.missing.first().cloned().unwrap_or_default()
                        ),
                    );
                }
                if dialog.overlapping_count > 0 {
                    crate::theme::status_label(
                        ui,
                        crate::theme::Status::Warning,
                        tlf!(
                            "{n} subtitles start before the one before them ends, such as {path}",
                            n = dialog.overlapping_count,
                            path = dialog.overlapping.first().cloned().unwrap_or_default()
                        ),
                    );
                }
                if left_out > 0 {
                    ui.label(tl!("OK leaves them out."));
                }
                let what = tl!("Click the picture to pick the color of the chosen item.");
                ui.label(what);
                let mut picked = None;
                if let Some(picture) = &dialog.picture {
                    let scale = (SHOWN.x / picture.width.max(1) as f32)
                        .min(SHOWN.y / picture.height.max(1) as f32)
                        .min(1.0);
                    let size =
                        egui::vec2(picture.width as f32 * scale, picture.height as f32 * scale);
                    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    picked = ui
                        .horizontal(|ui| {
                            let (rect, response) =
                                ui.allocate_exact_size(size, egui::Sense::click());
                            let response = response.named(what, (true, false));
                            ui.painter().image(
                                picture.texture.id(),
                                rect,
                                full,
                                crate::theme::NO_TINT,
                            );
                            let picked = response
                                .clicked()
                                .then(|| response.interact_pointer_pos())
                                .flatten()
                                .and_then(|at| pixel_at(rect, at, (picture.width, picture.height)))
                                .and_then(|(x, y)| {
                                    let index = (y * picture.width + x) * 4;
                                    let pixel = picture.rgba.get(index..index + 3)?;
                                    Some([*pixel.first()?, *pixel.get(1)?, *pixel.get(2)?])
                                });
                            let _ = response.on_hover_cursor(egui::CursorIcon::Crosshair);
                            // As the subtitle will be drawn, over a grey ground.
                            let (shown, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            ui.painter().rect_filled(shown, 0.0, crate::theme::gray(90));
                            if let Some((_, preview)) = &dialog.preview {
                                ui.painter().image(
                                    preview.id(),
                                    shown,
                                    full,
                                    crate::theme::NO_TINT,
                                );
                            }
                            picked
                        })
                        .inner;
                }
                if let Some(color) = picked {
                    let pick = dialog.pick;
                    *dialog.color_mut(pick) = color;
                }
                ui.add_space(crate::theme::TIGHT_GAP);
                // The radios first (the group), then each colour beside its radio is edited in a row of its own pass.
                let picks = [
                    (Pick::Background, tl!("Background"), tl!("Transparent")),
                    (Pick::Fill, tl!("Fill / Color 1"), tl!("The group's fill")),
                    (
                        Pick::Outline,
                        tl!("Outline / Color 2"),
                        tl!("The group's stroke"),
                    ),
                ];
                let mut colors = picks.map(|(pick, _, _)| *dialog.color_mut(pick));
                if let Some(pick) =
                    crate::widgets::radio_group(ui, tl!("Color"), dialog.pick, |ui| {
                        for ((pick, label, meaning), color) in picks.iter().zip(colors.iter_mut()) {
                            ui.horizontal(|ui| {
                                let _ = crate::widgets::radio(ui, *pick, *label);
                                ui.color_well_u8(tl!("Color:"), color);
                                ui.monospace(hex(*color));
                                ui.weak(*meaning);
                            });
                        }
                    })
                {
                    dialog.pick = pick;
                }
                for ((pick, _, _), color) in picks.iter().zip(colors) {
                    *dialog.color_mut(*pick) = color;
                }
                ui.weak(tl!(
                    "Any other color in the pictures takes the nearest of the three."
                ));
                ui.divider();
                ui.horizontal(|ui| {
                    ui.label(tl!("Timecode:"));
                    if let Some(relative) =
                        crate::widgets::radio_group(ui, tl!("Timecode:"), dialog.relative, |ui| {
                            ui.horizontal(|ui| {
                                let _ = crate::widgets::radio(ui, false, tl!("Absolute"));
                                let _ = crate::widgets::radio(ui, true, tl!("Relative"));
                            });
                        })
                    {
                        dialog.relative = relative;
                    }
                    ui.add_enabled(
                        dialog.relative,
                        crate::widgets::Text::singleline(&mut dialog.offset).desired_width(110.0),
                    );
                });
                if dialog.relative && offset.is_none() {
                    crate::theme::status_label(
                        ui,
                        crate::theme::Status::Error,
                        tl!("The offset is not a timecode."),
                    );
                }
            });
        match answer.accepted() {
            Some(true) => {
                // M6.1299: the next import starts with these (Encore remembers the colours chosen until it is started
                // again). Cancel keeps the ones before.
                self.image_script_colors = dialog.colors;
                let offset = if dialog.relative {
                    offset.unwrap_or(0)
                } else {
                    0
                };
                self.finish_image_script(&dialog, offset);
            }
            Some(false) => {}
            None => self.image_script_import = Some(dialog),
        }
    }

    /// 画像スクリプトを字幕アセットにして、字幕トラックの追加ダイアログを開く。
    fn finish_image_script(&mut self, dialog: &ImageScriptImport, offset: i64) {
        let mut params = Map::new();
        params.insert("path".to_owned(), json!(dialog.path.to_string_lossy()));
        params.insert("fab".to_owned(), json!(dialog.fab));
        if let Some(folder) = &dialog.folder {
            params.insert("folder".to_owned(), json!(folder.to_string_lossy()));
        }
        params.insert(
            "background".to_owned(),
            json!(hex(dialog.colors.background)),
        );
        params.insert("fill".to_owned(), json!(hex(dialog.colors.fill)));
        params.insert("outline".to_owned(), json!(hex(dialog.colors.outline)));
        // What the dialog said is not found or overlaps is left out (Encore's Skip).
        params.insert("skip".to_owned(), json!(true));
        if offset != 0 {
            params.insert("offset".to_owned(), json!(offset));
        }
        let Some(imported) = self.run_command("subtitle.importImageScript", Value::Object(params))
        else {
            return;
        };
        let Some(asset) = imported.get("asset").and_then(Value::as_u64).map(AssetId) else {
            return;
        };
        let count = imported.get("cues").and_then(Value::as_u64).unwrap_or(0);
        self.subtitle_cache
            .remove(&crate::subtitles::CueSource::File(asset));
        let language = crate::subtitles::language_from_name(&dialog.path).unwrap_or_else(|| {
            self.default_track_language(crate::track_dialog::TrackKind::Subtitle)
        });
        self.open_track_dialog_with(dialog.timeline, TrackKind::Subtitle, asset, language);
        self.status = tlf!("Read {n} subtitles", n = count);
    }
}

#[cfg(test)]
mod tests {
    use super::{hex, parse_offset, pixel_at};

    #[test]
    fn colours_offsets_and_clicks_are_read() {
        assert_eq!(hex([0x1e, 0xb4, 0x3c]), "#1eb43c");
        let settings = disccraft_project::DiscSettings {
            standard: disccraft_project::VideoStandard::Pal,
            ..disccraft_project::DiscSettings::default()
        };
        let second = 254_016_000_000;
        assert_eq!(parse_offset("00:00:01:00", &settings), Some(second));
        assert_eq!(parse_offset("-00:00:01:00", &settings), Some(-second));
        assert_eq!(parse_offset("soon", &settings), None);
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 50.0));
        assert_eq!(
            pixel_at(rect, egui::pos2(10.0, 10.0), (200, 100)),
            Some((0, 0))
        );
        assert_eq!(
            pixel_at(rect, egui::pos2(109.9, 59.9), (200, 100)),
            Some((199, 99))
        );
        assert_eq!(pixel_at(rect, egui::pos2(5.0, 10.0), (200, 100)), None);
    }

    /// M6.1299: Map Colors starts as Encore's does: background white, fill red and outline black the first time in a
    /// run of the app (it guessed them from the picture before), then with the colours last confirmed with OK (picked
    /// here on the picture), which the import takes too; Cancel keeps those, and a new run starts again from Encore's.
    #[test]
    #[allow(clippy::unwrap_used, clippy::indexing_slicing)]
    fn map_colors_starts_with_encores_colours_then_with_the_last_confirmed() {
        use crate::i18n::tl;
        use crate::ui_test::Window;
        use disccraft_project::{AssetKind, ImageCueColors, TimelineId};
        const BLUE: [u8; 3] = [0, 0, 255];
        const GREEN: [u8; 3] = [0, 255, 0];
        let dir = disccraft_test_support::TempDir::new("map-colours").unwrap();
        // 40 x 20: the left half blue, the right half green.
        {
            let file = std::fs::File::create(dir.join("one.png")).unwrap();
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 40, 20);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels: Vec<u8> = (0..20)
                .flat_map(|_| (0..40).flat_map(|x| if x < 20 { BLUE } else { GREEN }))
                .collect();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        let fab = dir.join("fab.txt");
        std::fs::write(&fab, "one.png 00;00;01;00 00;00;02;00 0 400 40 420\r\n").unwrap();
        let folder = dir.path().to_path_buf();
        // Timeline ▸ Import Subtitles ▸ FAB Image Script… with the script and its folder chosen: the colours the
        // dialog starts with.
        let open = |window: &mut Window, timeline: TimelineId| {
            let ctx = window.ctx.clone();
            window
                .app
                .read_image_script(&ctx, timeline, fab.clone(), Some(folder.clone()));
            let _ = window.settle();
            window
                .app
                .image_script_import
                .as_ref()
                .map(|dialog| dialog.colors)
        };
        // Where the dialog shows the picture, at `x` of its 40 pixels in the middle row.
        let on_picture = |window: &Window, x: f32| {
            let dialog = window.app.image_script_import.as_ref().unwrap();
            let texture = dialog.picture.as_ref().unwrap().texture.id();
            let (_, rect) = window
                .images
                .iter()
                .find(|(painted, _)| *painted == texture)
                .unwrap();
            egui::pos2(
                rect.min.x + rect.width() * (x + 0.5) / 40.0,
                rect.center().y,
            )
        };

        let mut window = Window::new();
        let timeline = TimelineId(window.timeline_with_video());
        assert_eq!(open(&mut window, timeline), Some(ImageCueColors::START));
        // The fill (picked first) from the green half, then the background from the blue half; the outline stays.
        let at = on_picture(&window, 30.0);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        let _ = window.click(tl!("Background"));
        let at = on_picture(&window, 5.0);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        let chosen = ImageCueColors {
            background: BLUE,
            fill: GREEN,
            outline: [0, 0, 0],
        };
        assert_eq!(
            window
                .app
                .image_script_import
                .as_ref()
                .map(|dialog| dialog.colors),
            Some(chosen)
        );
        let _ = window.click(tl!("OK"));
        assert!(window.app.image_script_import.is_none());
        let asset = window
            .app
            .session
            .project
            .assets
            .values()
            .find(|asset| asset.kind == AssetKind::Subtitle)
            .unwrap();
        let cues = asset.cues.as_ref().unwrap();
        assert_eq!(
            cues[0].image.as_ref().map(|image| image.colors),
            Some(chosen)
        );
        // The track dialog that OK opens, left.
        let _ = window.click(tl!("Cancel"));

        // The next import starts with them.
        assert_eq!(open(&mut window, timeline), Some(chosen));
        // Changed and cancelled: the next one still starts with those confirmed.
        let at = on_picture(&window, 5.0);
        let _ = window.click_at(at, egui::PointerButton::Primary);
        assert_eq!(
            window
                .app
                .image_script_import
                .as_ref()
                .map(|dialog| dialog.colors.fill),
            Some(BLUE)
        );
        let _ = window.click(tl!("Cancel"));
        assert!(window.app.image_script_import.is_none());
        assert_eq!(open(&mut window, timeline), Some(chosen));
        drop(window);

        // Another run of the app: Encore's again (they are not saved).
        let mut window = Window::new();
        let timeline = TimelineId(window.timeline_with_video());
        assert_eq!(open(&mut window, timeline), Some(ImageCueColors::START));
    }
}
