//! Menus on an HD frame (a Blu-ray disc whose titles are HD, ROADMAP M10): the menus are drawn and edited at the
//! HD size, as Encore's Blu-ray menus are. A menu laid out for SD moves onto the HD frame when the disc becomes HD
//! (and back): a 4:3 menu keeps its picture in the middle of the 16:9 frame, a 16:9 (anamorphic) menu fills it.

use crate::menu::{DropShadow, Menu, Rect, frame_size};
use crate::model::{DiscSettings, Project};

/// Width of the SD frame.
const SD_W: f64 = 720.0;

/// Whether the menus of `settings` are on an HD frame (square pixels, 16:9).
pub fn hd_frame(settings: &DiscSettings) -> bool {
    frame_size(settings).0 > 720
}

/// A rectangle laid out for a 720 x 480 4:3 menu (the library's presets, DiscCraft's own layouts), on the frame
/// of `settings`: on SD x and the width stay and y and the height follow the frame's height; on HD the 4:3
/// picture sits in the middle of the 16:9 frame.
pub fn design_rect(settings: &DiscSettings, rect: Rect) -> Rect {
    let (frame_w, frame_h) = frame_size(settings);
    let (fw, fh) = (f64::from(frame_w), f64::from(frame_h));
    let sy = fh / 480.0;
    let (sx, left) = if hd_frame(settings) {
        let picture_w = fh * 4.0 / 3.0;
        (picture_w / SD_W, (fw - picture_w) / 2.0)
    } else {
        (1.0, 0.0)
    };
    let x = left + f64::from(rect.x) * sx;
    let y = f64::from(rect.y) * sy;
    clamp(
        (x, y, f64::from(rect.w) * sx, f64::from(rect.h) * sy),
        (frame_w, frame_h),
    )
}

/// Where one frame's content shows on a 16:9 picture (0 to 1 across, 0 to 1 down): `(left, width)` across.
fn span(frame: (u16, u16), wide: bool) -> (f64, f64) {
    if frame.0 > 720 || wide {
        (0.0, 1.0)
    } else {
        // A 4:3 SD frame fills the middle three quarters of a 16:9 picture.
        (0.125, 0.75)
    }
}

/// The scale that moves a menu from one frame to another: `(sx, dx, sy)` with x' = dx + x * sx and y' = y * sy.
fn mapping(from: (u16, u16), to: (u16, u16), wide: bool, wide_after: bool) -> (f64, f64, f64) {
    let (from_left, from_w) = span(from, wide);
    let (to_left, to_w) = span(to, wide_after);
    let (fw, tw) = (f64::from(from.0.max(1)), f64::from(to.0.max(1)));
    // x / fw * from_w + from_left = (x' / tw) * to_w + to_left
    let sx = from_w / fw * tw / to_w;
    let dx = (from_left - to_left) / to_w * tw;
    let sy = f64::from(to.1) / f64::from(from.1.max(1));
    (sx, dx, sy)
}

fn clamp((x, y, w, h): (f64, f64, f64, f64), (frame_w, frame_h): (u16, u16)) -> Rect {
    let to_u16 = |value: f64, max: u16| -> u16 {
        // Inside 0..=max, so the cast is exact.
        value.round().clamp(0.0, f64::from(max)) as u16
    };
    let x = to_u16(x, frame_w.saturating_sub(1));
    let y = to_u16(y, frame_h.saturating_sub(1));
    Rect {
        x,
        y,
        w: to_u16(w, frame_w.saturating_sub(x)).max(1),
        h: to_u16(h, frame_h.saturating_sub(y)).max(1),
    }
}

fn scale_shadow(shadow: &mut Option<DropShadow>, sy: f64) {
    if let Some(shadow) = shadow {
        let scale = |value: u8| (f64::from(value) * sy).round().clamp(0.0, 255.0) as u8;
        shadow.distance = scale(shadow.distance);
        shadow.size = scale(shadow.size);
    }
}

/// Moves `menu` from a frame of `from` to a frame of `to`.
fn retarget_menu(menu: &mut Menu, from: (u16, u16), to: (u16, u16)) {
    let wide = menu.widescreen;
    // On HD the frame itself is 16:9 (square pixels); back on SD the menu is a 16:9 one.
    let wide_after = if to.0 > 720 {
        false
    } else {
        wide || from.0 > 720
    };
    let (sx, dx, sy) = mapping(from, to, wide, wide_after);
    move_menu(menu, [sx, dx, sy, 0.0], to);
    menu.widescreen = wide_after;
}

/// Moves everything placed on `menu` (its buttons, texts, graphics, converted PSD sets, its PSD and its guides) by
/// `[sx, dx, sy, dy]` (x' = dx + x sx, y' = dy + y sy) into a frame of `to`; texts and shadows grow with the height, and
/// texts with a frame scale of their own (M6.1345) as much wider as the move stretches across.
pub(crate) fn move_menu(menu: &mut Menu, [sx, dx, sy, dy]: [f64; 4], to: (u16, u16)) {
    let move_rect = |rect: Rect| {
        clamp(
            (
                dx + f64::from(rect.x) * sx,
                dy + f64::from(rect.y) * sy,
                f64::from(rect.w) * sx,
                f64::from(rect.h) * sy,
            ),
            to,
        )
    };
    for button in &mut menu.buttons {
        button.set_rect(move_rect(button.rect));
        scale_shadow(&mut button.shadow, sy);
    }
    // M6.1345: a text (or a button's text) with a frame scale of its own stretches with what it is placed on, as
    // Encore's texts, which it writes into the menu's document, do; one from before M6.1345 is drawn as the menu's
    // aspect ratio says, as before.
    let ratio = sx / sy;
    if ratio.is_finite() && ratio > 0.0 {
        let rescale = |scale: &mut Option<u16>| {
            if let Some(value) = scale.as_mut() {
                // Within the u16 range after the clamp, so the cast is exact.
                *value = (f64::from(*value) * ratio).round().clamp(
                    f64::from(crate::menu::MIN_FRAME_SCALE),
                    f64::from(crate::menu::MAX_FRAME_SCALE),
                ) as u16;
            }
        };
        for text in &mut menu.texts {
            rescale(&mut text.frame_scale);
        }
        for button in &mut menu.buttons {
            rescale(&mut button.label_frame_scale);
        }
    }
    for text in &mut menu.texts {
        let at = move_rect(Rect {
            x: text.x,
            y: text.y,
            w: 1,
            h: 1,
        });
        text.x = at.x;
        text.y = at.y;
        text.size = (f64::from(text.size) * sy)
            .round()
            .clamp(1.0, f64::from(u16::MAX)) as u16;
        scale_shadow(&mut text.shadow, sy);
    }
    for graphic in &mut menu.graphics {
        graphic.rect = move_rect(graphic.rect);
        scale_shadow(&mut graphic.shadow, sy);
    }
    // M6.1263: a PSD button's set converted to an object stays where its button had it, as the buttons move.
    for converted in &mut menu.converted_psd_sets {
        if let Some(rect) = converted.rect.as_mut() {
            let moved = move_rect(*rect);
            // M6.1324: its video frame's own move scales with it, as a button's does (`Button::set_rect`).
            if let Some(thumbnail) = converted.thumbnail.as_mut() {
                let by = |new: u16, old: u16| f64::from(new) / f64::from(old.max(1));
                let (bx, by) = (by(moved.w, rect.w), by(moved.h, rect.h));
                // Finite ratios of u16 sides; `as` saturates.
                let scaled = |value: i16, by: f64| (f64::from(value) * by).round() as i16;
                thumbnail.offset = [
                    scaled(thumbnail.offset[0], bx),
                    scaled(thumbnail.offset[1], by),
                ];
            }
            *rect = moved;
        }
    }
    // M6.1285: and the PSD fitted into the frame, its button sets with the buttons made from them.
    if let Some(fit) = menu.psd_fit.as_mut() {
        fit.rect = move_rect(fit.rect);
        // M6.1479: the place before rounding was the old frame's (it would not fit the moved rect and go unused).
        fit.exact_place = None;
    }
    // M6.1469: a guide off the picture (above or left of it too) moves with it.
    for guide in &mut menu.guides {
        let place = f64::from(guide.place());
        let limit = f64::from(crate::menu::MAX_GUIDE_PLACE);
        let moved = match guide.orientation {
            crate::menu::GuideOrientation::Horizontal => dy + place * sy,
            crate::menu::GuideOrientation::Vertical => dx + place * sx,
        }
        .round()
        .clamp(-limit, limit) as i32;
        *guide = crate::menu::Guide::at(guide.orientation, moved);
    }
}

impl Project {
    /// After the disc's settings changed from `before`, moves every menu onto the new frame when it went to or
    /// from HD (an SD-to-SD change, such as NTSC to PAL, leaves the menus as they are).
    pub fn retarget_menus(&mut self, before: &DiscSettings) {
        let (from, to) = (frame_size(before), frame_size(&self.settings));
        if from.0 > 720 || to.0 > 720 {
            self.fit_menus(before);
        }
    }

    /// M6.1414: [`Self::retarget_menus`] between two SD frames too: a pop-up menu drawn over a title of the other TV
    /// standard than its disc's fills that one's frame.
    pub fn fit_menus(&mut self, before: &DiscSettings) {
        let (from, to) = (frame_size(before), frame_size(&self.settings));
        if from == to {
            return;
        }
        for menu in self.menus.values_mut() {
            retarget_menu(menu, from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{design_rect, hd_frame};
    use crate::model::{BdVideo, DiscKind, DiscSettings, Project};
    use crate::{Link, Rect};

    fn hd() -> DiscSettings {
        DiscSettings {
            kind: DiscKind::BluRay,
            bd_video: BdVideo::Hd1080p23,
            ..DiscSettings::default()
        }
    }

    #[test]
    fn an_sd_layout_sits_in_the_middle_of_an_hd_frame() {
        let rect = Rect {
            x: 0,
            y: 0,
            w: 720,
            h: 480,
        };
        assert!(!hd_frame(&DiscSettings::default()));
        assert!(hd_frame(&hd()));
        assert_eq!(design_rect(&DiscSettings::default(), rect), rect);
        assert_eq!(
            design_rect(&hd(), rect),
            Rect {
                x: 240,
                y: 0,
                w: 1440,
                h: 1080
            }
        );
        // On a DVD-sized Blu-ray (SD), nothing moves even when the HD video is chosen for a DVD project.
        let dvd = DiscSettings {
            bd_video: BdVideo::Hd1080p23,
            ..DiscSettings::default()
        };
        assert!(!hd_frame(&dvd));
    }

    #[test]
    fn menus_move_to_hd_and_back() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let menu = project.add_menu(None)?;
        let rect = Rect {
            x: 100,
            y: 200,
            w: 200,
            h: 40,
        };
        let _ = project.add_button(menu, "Play".to_owned(), Some(rect), Link::Stop)?;
        // M6.1263: a PSD button's set converted to an object where the button had it.
        if let Some(found) = project.menu_mut(menu) {
            found.converted_psd_sets.push(crate::ConvertedPsdSet {
                set: crate::DeletedPsdSet {
                    layer: Some(3),
                    name: String::new(),
                },
                rect: Some(rect),
                orientation: crate::Orientation::default(),
                thumbnail: None,
            });
            // M6.1285: a PSD fitted into the frame at the button's place.
            found.psd_fit = Some(crate::PsdFit {
                canvas: [640, 480],
                rect,
                nearest: false,
                exact_width: None,
                exact_place: None,
            });
        }
        let wide = project.add_menu(None)?;
        let _ = project.add_button(wide, "Play".to_owned(), Some(rect), Link::Stop)?;
        if let Some(found) = project.menu_mut(wide) {
            found.widescreen = true;
        }

        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Hd1080p23;
        project.retarget_menus(&before);
        let moved = |project: &Project, id| {
            project
                .menu(id)
                .and_then(|m| m.buttons.first())
                .map(|b| b.rect)
        };
        // 4:3: x 240 + 2x, y 2.25y.
        assert_eq!(
            moved(&project, menu),
            Some(Rect {
                x: 440,
                y: 450,
                w: 400,
                h: 90
            })
        );
        let object = |project: &Project| {
            project
                .menu(menu)
                .and_then(|m| m.converted_psd_sets.first())
                .and_then(|converted| converted.rect)
        };
        assert_eq!(
            object(&project),
            moved(&project, menu),
            "the object with it"
        );
        let fitted = |project: &Project| {
            project
                .menu(menu)
                .and_then(|m| m.psd_fit)
                .map(|fit| fit.rect)
        };
        assert_eq!(fitted(&project), moved(&project, menu), "the PSD with it");
        // 16:9 SD: x 8/3 x.
        assert_eq!(
            moved(&project, wide),
            Some(Rect {
                x: 267,
                y: 450,
                w: 533,
                h: 90
            })
        );
        assert!(project.menu(menu).is_some_and(|m| !m.widescreen));

        // Back to SD: the 16:9 menu is where it was; the 4:3 one is the same picture as a 16:9 menu.
        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Sd;
        project.retarget_menus(&before);
        assert_eq!(moved(&project, wide), Some(rect));
        assert!(project.menu(wide).is_some_and(|m| m.widescreen));
        assert_eq!(
            moved(&project, menu),
            Some(Rect {
                x: 165,
                y: 200,
                w: 150,
                h: 40
            })
        );
        Ok(())
    }

    /// M6.1345: a text made now gets Encore's frame scale (1 / the pixel aspect ratio: NTSC 11/10 on 4:3 and 33/40 on
    /// 16:9, PAL 702/768 and 702/1024, HD 1), and keeps it when the menu's aspect ratio changes; moved to HD and back,
    /// it stretches with the menu, so a 4:3 text comes back as a 16:9 menu's; a text from before M6.1345 keeps none.
    #[test]
    fn a_text_s_frame_scale_is_encore_s_and_moves_with_its_menu()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::{MenuText, VideoStandard, drawn_frame_scale, new_frame_scale};
        let pal = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };
        let scales = [
            new_frame_scale(&DiscSettings::default(), false),
            new_frame_scale(&DiscSettings::default(), true),
            new_frame_scale(&pal, false),
            new_frame_scale(&pal, true),
            new_frame_scale(&hd(), false),
            new_frame_scale(&hd(), true),
        ];
        assert_eq!(scales, [11_000, 8_250, 9_141, 6_855, 10_000, 10_000]);
        // Drawn: its own within reason, or before M6.1345 1 on 4:3 and 3/4 on 16:9.
        assert!((drawn_frame_scale(Some(11_000), true) - 1.1).abs() < 1e-6);
        assert!((drawn_frame_scale(None, false) - 1.0).abs() < 1e-6);
        assert!((drawn_frame_scale(None, true) - 0.75).abs() < 1e-6);
        assert!((drawn_frame_scale(Some(0), false) - 0.25).abs() < 1e-6);
        assert!((drawn_frame_scale(Some(u16::MAX), false) - 4.0).abs() < 1e-6);

        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let menu = project.add_menu(None)?;
        let _ = project.add_button(menu, "Play".to_owned(), None, Link::Stop)?;
        let found = project.menu_mut(menu).ok_or("menu")?;
        let mut text: MenuText =
            serde_json::from_value(serde_json::json!({ "text": "Film", "x": 100, "y": 40 }))?;
        text.frame_scale = Some(11_000);
        found.texts.push(text.clone());
        text.frame_scale = None;
        found.texts.push(text);
        // Made on 4:3, it stays so on 16:9.
        found.widescreen = true;
        let scales = |project: &Project| {
            project
                .menu(menu)
                .map(|m| {
                    (
                        m.texts.iter().map(|t| t.frame_scale).collect::<Vec<_>>(),
                        m.buttons.first().and_then(|b| b.label_frame_scale),
                    )
                })
                .unwrap_or_default()
        };
        assert_eq!(scales(&project), (vec![Some(11_000), None], Some(11_000)));

        // To HD: across 8/3 and down 9/4.
        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Hd1080p23;
        project.retarget_menus(&before);
        assert_eq!(scales(&project), (vec![Some(13_037), None], Some(13_037)));
        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Sd;
        project.retarget_menus(&before);
        assert_eq!(scales(&project), (vec![Some(11_000), None], Some(11_000)));

        // A 4:3 menu's text made on it goes to HD as Encore's 4:3 picture in the middle of the frame (across 2, down
        // 9/4), and comes back on a 16:9 menu, as a text made on one.
        project.menu_mut(menu).ok_or("menu")?.widescreen = false;
        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Hd1080p23;
        project.retarget_menus(&before);
        assert_eq!(scales(&project), (vec![Some(9_778), None], Some(9_778)));
        let before = project.settings.clone();
        project.settings.bd_video = BdVideo::Sd;
        project.retarget_menus(&before);
        assert_eq!(scales(&project), (vec![Some(8_250), None], Some(8_250)));
        assert!(project.menu(menu).is_some_and(|m| m.widescreen));
        Ok(())
    }
}
