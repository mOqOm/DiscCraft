//! Where a menu's layered document (its PSD) lies in the menu's frame (M6.1285). Encore CS6 keeps a PSD's pixel aspect
//! ratio and fits it into a DVD menu's frame as it fits pictures (docs/encore-behavior.md 9.62): the whole 720 x 480
//! frame is 15:11 (20:11 at 16:9; PAL's 160:117 and 640:351), so a 640 x 480 PSD of square pixels lies about 704 wide
//! from x 8 (M6.1479: Encore's picture 703 from x 9, by Adobe's pixel aspect ratios; docs/encore-behavior.md 9.122), its
//! (40, 40) 60 x 40 button 66 wide from x 52, and a 720 x 480 one of square pixels 436 high from y 22, while one of the
//! frame's own pixels (D1/DV NTSC 0.9091) fills the frame as it is. DiscCraft stretched every PSD over the
//! whole frame (M6.401), and a menu made so keeps it ([`Menu::psd_fit`] `None`): one mapping ([`CanvasPlace`]) takes
//! the document's places into the frame for the menu's picture, its button sets and their highlights, the editor, the
//! preview, the disc and the PSD written back for editing.

use crate::menu::{Menu, Rect, active_width};
use serde::{Deserialize, Serialize};

/// Where the canvas of a menu's layered document lies in the menu's frame ([`fit_document`], M6.1285), and the canvas
/// it was fitted for ([`Menu::psd_fit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PsdFit {
    /// The document's canvas, width and height in pixels, when it was fitted: a document taken in again at this size
    /// stays where it is (its pixel aspect ratio may not have been written back with it).
    pub canvas: [u32; 2],
    /// Where the canvas lies in the frame.
    pub rect: Rect,
    /// M6.1366: each edge of a place on the canvas goes to the nearest frame pixel (halves up), as Encore puts a scaled
    /// PSD's button highlights and Blu-ray buttons (docs/encore-behavior.md 9.99). `false` for a fit made before, whose
    /// places were rounded down and stay so (its buttons and pictures do not move).
    #[serde(default, skip_serializing_if = "crate::menu::is_false")]
    pub nearest: bool,
    /// M6.1366: the canvas's width in the frame before it was rounded to whole pixels (numerator and denominator), when
    /// it lies between bars at the sides of the frame. Encore puts a PSD's button highlights by it: an 854 x 480 PSD's
    /// over 704.55 pixels from x 7.73 on a 16:9 DVD menu, where its picture takes 705 (docs/encore-behavior.md 9.99).
    /// Used only with [`PsdFit::nearest`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact_width: Option<[u64; 2]>,
    /// M6.1479: where Encore fits the canvas in the frame before it is rounded to whole pixels, as its left, top, width
    /// and height over a denominator (the fifth), in the frame's pixels, for a DVD frame's PSD of square pixels
    /// (`encore_place`): Encore puts the PSD's button highlights by it (a 720 x 480 PSD's over 719.39 pixels from x
    /// 0.30, where its picture takes 719 from x 1; docs/encore-behavior.md 9.122). Written only when it puts an edge of
    /// some place elsewhere than [`PsdFit::rect`] does; used only with [`PsdFit::nearest`], before
    /// [`PsdFit::exact_width`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact_place: Option<[u64; 5]>,
}

impl PsdFit {
    /// Whether the canvas lies over the whole of a frame of `frame` pixels (as a PSD was stretched before M6.1285).
    #[must_use]
    pub fn fills(&self, frame: (u16, u16)) -> bool {
        self.rect == whole(frame)
    }
}

/// One over the largest difference between a frame-sized document's shape and the frame's that still counts it as
/// the frame's own and puts it over the whole frame (the conversion's, M6.644): 1/30, beyond the 720 / 704 of the two
/// ways of counting a DVD pixel (2.3 %), far below the difference between 4:3 and 16:9.
const SAME_FRAME_SHARE: u128 = 30;

/// The whole of a frame of `frame` pixels.
fn whole((width, height): (u16, u16)) -> Rect {
    Rect {
        x: 0,
        y: 0,
        w: width,
        h: height,
    }
}

/// Where `fit` puts a document in a frame of `frame` pixels: its rect, when that lies inside the frame; else (none, or
/// one made for another frame or damaged) the whole frame.
fn rect_in(fit: Option<&PsdFit>, frame: (u16, u16)) -> Rect {
    fit.map(|fit| fit.rect)
        .filter(|rect| {
            rect.w > 0
                && rect.h > 0
                && u32::from(rect.x) + u32::from(rect.w) <= u32::from(frame.0)
                && u32::from(rect.y) + u32::from(rect.h) <= u32::from(frame.1)
        })
        .unwrap_or_else(|| whole(frame))
}

/// Where `menu`'s layered document is drawn in its frame of `frame` pixels (M6.1285, [`Menu::psd_fit`]): where it was
/// fitted, else over the whole frame.
#[must_use]
pub fn document_rect(menu: &Menu, frame: (u16, u16)) -> Rect {
    rect_in(menu.psd_fit.as_ref(), frame)
}

/// M6.1296: the shape of a pixel (width to height, as small numbers) of a menu's frame of `frame` pixels that is 16:9
/// when `wide` and 4:3 otherwise, as a PSD of the frame's own pixels states it (Photoshop's resource 1064; Encore's menu
/// PSDs): on a DVD's frame, whose middle [`active_width`] pixels are the 4:3 or 16:9 picture, NTSC's 10:11 and 40:33
/// and PAL's 128:117 (Adobe's 1.0940) and 512:351 (1.4587); square on an HD frame.
#[must_use]
pub fn frame_pixel(frame: (u16, u16), wide: bool) -> (u32, u32) {
    let active = active_width(frame);
    if active >= frame.0 || active == 0 || frame.1 == 0 {
        return (1, 1);
    }
    let (shape_w, shape_h) = if wide { (16, 9) } else { (4, 3) };
    let (across, down) = (shape_w * u32::from(frame.1), shape_h * u32::from(active));
    let (mut a, mut b) = (across, down);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (across / a, down / a)
}

/// M6.1293: where Encore puts a still picture of `size` pixels, each `pixel` as the file states it (width to height;
/// square for `None`), set in the place of the bottom layer of `menu`'s layered document of `canvas` pixels (Library ▸
/// Set Background; docs/encore-behavior.md 9.62) in its frame of `frame` pixels: at its own size and shape, one of its
/// lines one of the document's, its middle on the document's ([`document_rect`]). As x, y, width and height in the
/// frame's pixels; a picture larger than the document reaches beyond its rect (Encore cuts it to the document, and
/// leaves white where a smaller one does not reach). Encore put a 1500 x 2000 picture 550 wide from x 86 on a 16:9 menu
/// of a 1440 x 1080 PSD of 4:3 pixels, and one of 3000 x 2000 137.5 frame pixels to its 375 across on a 1920 x 1080
/// PSD.
#[must_use]
pub fn bottom_picture_place(
    menu: &Menu,
    canvas: (u32, u32),
    size: (u32, u32),
    pixel: Option<(u32, u32)>,
    frame: (u16, u16),
) -> [f64; 4] {
    let rect = document_rect(menu, frame);
    let lines = f64::from(rect.h) / f64::from(canvas.1.max(1));
    let (across, down) = pixel
        .filter(|(across, down)| *across > 0 && *down > 0)
        .unwrap_or((1, 1));
    let active = active_width(frame);
    // How wide one of the frame's pixels is shown, its height one: square on an HD frame.
    let frame_pixel = if active >= frame.0 || active == 0 {
        1.0
    } else {
        let shape = if menu.widescreen {
            16.0 / 9.0
        } else {
            4.0 / 3.0
        };
        shape * f64::from(frame.1) / f64::from(active)
    };
    let w = f64::from(size.0) * f64::from(across) / f64::from(down) * lines / frame_pixel;
    let h = f64::from(size.1) * lines;
    let x = f64::from(rect.x) + (f64::from(rect.w) - w) / 2.0;
    let y = f64::from(rect.y) + (f64::from(rect.h) - h) / 2.0;
    [x, y, w, h]
}

/// The frames Encore CS6 weighs a PSD taken in as a menu against (M6.1289, M6.1293, docs/encore-behavior.md 9.62):
/// width in square pixels, height, and whether the frame is 16:9. The 4:3 ones are NTSC's and PAL's in square pixels
/// and one between them, the 16:9 ones the DVD frame's own 720 pixels of NTSC's 40:33 and PAL's 512:351, and 1366 x
/// 768.
const MENU_SHAPES: [(f64, f64, bool); 6] = [
    (640.0, 480.0, false),
    (704.0, 528.0, false),
    (768.0, 576.0, false),
    (720.0 * 40.0 / 33.0, 480.0, true),
    (720.0 * 512.0 / 351.0, 576.0, true),
    (1366.0, 768.0, true),
];

/// M6.1293: how much more a PSD's height counts than its width in the distance to the frames of [`MENU_SHAPES`].
const MENU_HEIGHT_WEIGHT: f64 = 1.5;

/// M6.1289: whether Encore makes the menu of a PSD of `canvas` pixels, each `pixel` as the document states it (width
/// to height; square when it does not say), 16:9 when it is taken in for a DVD frame of `frame` pixels
/// (docs/encore-behavior.md 9.62). A PSD of the frame's size is 16:9 when its pixels are nearer the frame's 16:9 ones
/// than its 4:3 ones (NTSC 40:33 against 10:11); one of 480 lines within 10 pixels of 640 wide, or of 576 lines within
/// 10 of 768, is 4:3, whatever its pixels; any other takes the aspect ratio of the frame of [`MENU_SHAPES`] nearest to
/// its picture (its width in square pixels and its height, by their ratios, the height [`MENU_HEIGHT_WEIGHT`] times),
/// not of its shape alone: a small 16:9 picture (640 x 360) makes a 4:3 menu and a large 4:3 one (960 x 720) a 16:9
/// menu. M6.1293: Encore decides it the same way in an NTSC and a PAL project; that gives 225 of 231 measurements what
/// Encore gave them (Encore made 780 x 500 and 840 x 760 4:3, 856 x 720, 860 x 720 (twice) and 800 x 1000 16:9; the
/// rule is not known). M6.1296: a PSD that does not state its pixels is of square pixels, of the frame's size too, as
/// Encore takes it (a 720 x 480 one makes a 4:3 menu). `None` on an HD frame.
#[must_use]
pub fn document_menu_wide(
    canvas: (u32, u32),
    pixel: Option<(u32, u32)>,
    frame: (u16, u16),
) -> Option<bool> {
    let active = active_width(frame);
    if active >= frame.0 || canvas.0 == 0 || canvas.1 == 0 {
        return None;
    }
    let (across, down) = pixel
        .filter(|(across, down)| *across > 0 && *down > 0)
        .unwrap_or((1, 1));
    if canvas == (u32::from(frame.0), u32::from(frame.1)) {
        // across / down against the middle of the frame's two: (4/3 + 16/9) / 2 x lines / active = 14 x lines / (9 x
        // active).
        let left = u128::from(across) * 9 * u128::from(active);
        let right = 14 * u128::from(frame.1) * u128::from(down);
        return Some(left > right);
    }
    if canvas.1 == 480 && canvas.0.abs_diff(640) <= 10
        || canvas.1 == 576 && canvas.0.abs_diff(768) <= 10
    {
        return Some(false);
    }
    let width = f64::from(canvas.0) * f64::from(across) / f64::from(down);
    let height = f64::from(canvas.1);
    MENU_SHAPES
        .iter()
        .map(|&(w, h, wide)| {
            let distance = (width / w).ln().abs() + MENU_HEIGHT_WEIGHT * (height / h).ln().abs();
            (distance, wide)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, wide)| wide)
}

/// M6.1289, M6.1293: whether Encore CS6 keeps a PSD of `canvas` pixels (each `pixel` as it states) where it lies in a
/// frame of `frame` pixels when its menu's aspect ratio changes (docs/encore-behavior.md 9.62): only the menu's 4:3 /
/// 16:9 changes, and the picture's shape with it. Encore kept every PSD measured that states pixels that are not
/// square (640 x 480 at 10/11 and 40/33, 720 x 576 at 128/117, 1280 x 1080 at 3/2, 1440 x 1080 at 4/3, ...) and the
/// frame's own pixels over the whole frame; a PSD of square pixels it kept unless [`square_document_moves`]. M6.1296:
/// a PSD of the frame's size that the menu has over the whole frame (`fit`: one that states no pixels, taken in before
/// M6.1296 as one of the frame's pixels) stays there too.
fn document_keeps_place(
    canvas: (u32, u32),
    pixel: Option<(u32, u32)>,
    frame: (u16, u16),
    fit: &PsdFit,
) -> bool {
    if canvas == (u32::from(frame.0), u32::from(frame.1))
        && (fit.fills(frame)
            || [false, true]
                .into_iter()
                .any(|wide| fit_document(canvas, pixel, frame, wide).fills(frame)))
    {
        return true;
    }
    match pixel {
        Some((across, down)) if across != down => true,
        _ => !square_document_moves(canvas),
    }
}

/// M6.1293: whether Encore fits a PSD of `canvas` square pixels anew when its menu's aspect ratio changes, as measured
/// on 89 sizes of square pixels in NTSC DVD menus (docs/encore-behavior.md 9.62; all 89 as Encore did, but the rule
/// is a drawing of what was seen, not Encore's own): a PSD 650 to 1199 pixels wide and less than 656 high, except one
/// 685 to 790 wide and at least 515 high (720 x 540, 768 x 576, 760 x 600 stay) that is not 700 to 720 wide and 556
/// to 580 high (704 x 576 and 720 x 576 move). Narrower, wider or higher PSDs (640 x 480, 1280 x 720, 960 x 720,
/// 1920 x 1080) stay where they lie; 720 x 480, 854 x 480, 800 x 600, 960 x 540 and 1024 x 576 move. M6.1341: a PAL
/// project the same, 28 of 29 measured; Encore fits 840 x 760 anew from 4:3 to 16:9 (in NTSC too), which this keeps.
fn square_document_moves(canvas: (u32, u32)) -> bool {
    let (w, h) = canvas;
    let band = (650..1200).contains(&w) && h < 656;
    let island = (685..=790).contains(&w)
        && h >= 515
        && !((700..=720).contains(&w) && (556..=580).contains(&h));
    band && !island
}

/// M6.1289: as Encore does when `menu`'s aspect ratio becomes 16:9 (`wide`) or 4:3 on a DVD frame of `frame` pixels,
/// fits its layered document (each pixel `pixel` as the document states it) anew at its own shape and moves
/// everything placed on it with it (its buttons, texts, graphics, guides), unless Encore keeps the document where it
/// lies (`document_keeps_place`). A menu whose document is stretched over the frame (made before M6.1285, or not
/// from a PSD) and a menu on an HD frame stay as they are. The menu's own aspect ratio is left to the caller.
pub fn refit_for_aspect(menu: &mut Menu, pixel: Option<(u32, u32)>, frame: (u16, u16), wide: bool) {
    let Some(fit) = menu.psd_fit else {
        return;
    };
    let canvas = (fit.canvas[0], fit.canvas[1]);
    if menu.widescreen == wide
        || active_width(frame) >= frame.0
        || document_keeps_place(canvas, pixel, frame, &fit)
    {
        return;
    }
    let from = document_rect(menu, frame);
    let to = fit_document(canvas, pixel, frame, wide);
    let sx = f64::from(to.rect.w) / f64::from(from.w.max(1));
    let sy = f64::from(to.rect.h) / f64::from(from.h.max(1));
    let dx = f64::from(to.rect.x) - f64::from(from.x) * sx;
    let dy = f64::from(to.rect.y) - f64::from(from.y) * sy;
    crate::hd_frame::move_menu(menu, [sx, dx, sy, dy], frame);
    // M6.1366: a menu fitted before keeps rounding its places down (without an exact width or place).
    menu.psd_fit = Some(PsdFit {
        nearest: fit.nearest,
        exact_width: to.exact_width.filter(|_| fit.nearest),
        exact_place: to.exact_place.filter(|_| fit.nearest),
        ..to
    });
}

/// M6.1285: where a layered document of `canvas` pixels, each `pixel` as the document states it (width to height;
/// `None` when it does not say), lies in a menu's frame of `frame` pixels that is 16:9 when `wide`, as Encore fits it
/// (docs/encore-behavior.md 9.62): on a DVD's frame, which is 4:3 (16:9) over its middle [`active_width`] pixels, at
/// its own shape between black bars, in the middle; over the whole frame when it is the frame's size and shape (a PSD
/// of the frame's own pixels). A document that does not say is of square pixels (M6.1296, at the frame's size too, as
/// Encore takes it: a 720 x 480 one lies 436 high from y 22 in an NTSC frame, a 720 x 576 one about 658 wide from x 31
/// in a PAL frame; DiscCraft took one of the frame's size as one of the frame's pixels before, and states the frame's
/// pixels in the PSDs it writes, [`frame_pixel`]). M6.1289: an HD frame's pixels are square
/// and the frame is 16:9 whatever `wide` says; a document of another shape lies there at its own shape too (Encore put
/// a 640 x 480 PSD 1440 x 1080 from x 240 and a 2000 x 1000 one 1920 x 960 from y 60), and one of a DVD frame's size
/// that states that frame's own pixels (Encore's menu PSDs) is that frame's 4:3 or 16:9 picture. M6.1479: a document
/// of square pixels on a DVD frame of 720 x 480 or 720 x 576 lies where Encore puts its picture (`encore_place`: a
/// 640 x 480 one 703 wide from x 9, a 720 x 480 one 719 x 436 from (1, 22)), its buttons by the exact place
/// ([`PsdFit::exact_place`]). M6.1485: on an HD frame too (a 1366 x 768 one 1280 x 719 from (0, 1) on a 1280 x 720
/// frame, its buttons from 0.18 down).
#[must_use]
pub fn fit_document(
    canvas: (u32, u32),
    pixel: Option<(u32, u32)>,
    frame: (u16, u16),
    wide: bool,
) -> PsdFit {
    let fit = PsdFit {
        canvas: [canvas.0, canvas.1],
        rect: whole(frame),
        nearest: true,
        exact_width: None,
        exact_place: None,
    };
    if canvas.0 == 0 || canvas.1 == 0 || frame.0 == 0 || frame.1 == 0 {
        return fit;
    }
    let frame_sized = canvas == (u32::from(frame.0), u32::from(frame.1));
    let (across, down) = pixel
        .filter(|(across, down)| *across > 0 && *down > 0)
        .unwrap_or((1, 1));
    let active = active_width(frame);
    // M6.1479 (docs/encore-behavior.md 9.122): Encore's own fit for a PSD of square pixels on a DVD frame, and M6.1485
    // (9.124) on an HD one. Other pixels were not measured and lie as M6.1366 put them.
    if across == down
        && let Some(place) = encore_place(canvas, frame, wide)
    {
        let fit = PsdFit {
            rect: place_rect(place, frame),
            ..fit
        };
        return PsdFit {
            exact_place: place_moves_edges(&fit, place, frame).then_some(place),
            ..fit
        };
    }
    // The document's shape over the frame's, as `left` to `right`.
    let (left, right) = if active >= frame.0 {
        // An HD frame of square pixels: the document's (width x across) / (height x down) against the frame's.
        let (width, height) = dvd_picture(canvas, pixel).unwrap_or((
            u128::from(canvas.0) * u128::from(across),
            u128::from(canvas.1) * u128::from(down),
        ));
        (width * u128::from(frame.1), u128::from(frame.0) * height)
    } else {
        // canvas.0 x across / (canvas.1 x down) against shape_w x frame.0 / (shape_h x active).
        let (shape_w, shape_h): (u128, u128) = if wide { (16, 9) } else { (4, 3) };
        (
            u128::from(canvas.0) * u128::from(across) * shape_h * u128::from(active),
            shape_w * u128::from(frame.0) * u128::from(canvas.1) * u128::from(down),
        )
    };
    if right == 0 || left == 0 || left == right {
        return fit;
    }
    if frame_sized && left.abs_diff(right) * SAME_FRAME_SHARE <= right {
        return fit;
    }
    // `length * share / whole`, to the nearest pixel, at least one.
    let part = |length: u16, share: u128, whole: u128| -> u16 {
        let exact = (u128::from(length) * share * 2 + whole) / (whole * 2);
        u16::try_from(exact.clamp(1, u128::from(length))).unwrap_or(length)
    };
    let (rect, exact_width) = if left > right {
        // Wider than the frame: across the whole of it, bars above and below.
        let h = part(frame.1, right, left);
        let rect = Rect {
            x: 0,
            y: (frame.1 - h) / 2,
            w: frame.0,
            h,
        };
        (rect, None)
    } else {
        let w = part(frame.0, left, right);
        let rect = Rect {
            x: (frame.0 - w) / 2,
            y: 0,
            w,
            h: frame.1,
        };
        (rect, lowest_terms(u128::from(frame.0) * left, right))
    };
    PsdFit {
        rect,
        exact_width,
        ..fit
    }
}

/// `numerator / denominator` in lowest terms, when both then fit in 64 bits (M6.1366).
fn lowest_terms(numerator: u128, denominator: u128) -> Option<[u64; 2]> {
    let (mut a, mut b) = (numerator, denominator);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let common = a.max(1);
    Some([
        u64::try_from(numerator / common).ok()?,
        u64::try_from(denominator / common).ok()?,
    ])
}

/// M6.1525: the shape of a pixel (width to height) of a menu's frame of `frame` pixels that is 16:9 when `wide`, as
/// Encore CS6 takes it, in ten-thousandths ([`adobe_pixel`]: NTSC's 0.9091 and 1.2121, PAL's 1.0940 and 1.4587, square
/// on an HD frame; docs/encore-behavior.md 9.122); [`frame_pixel`]'s on another frame. Encore fits a still dropped on a
/// replacement layer so (a 100 x 100 one 65 wide in a box 60 high: 9.133).
#[must_use]
pub fn encore_frame_pixel(frame: (u16, u16), wide: bool) -> (u32, u32) {
    let unit = u32::try_from(ADOBE_PIXEL_UNIT).unwrap_or(10_000);
    match adobe_pixel(frame, wide).and_then(|pixel| u32::try_from(pixel).ok()) {
        Some(pixel) => (pixel, unit),
        None => frame_pixel(frame, wide),
    }
}

/// The denominator of [`adobe_pixel`]'s pixel aspect ratios.
const ADOBE_PIXEL_UNIT: u128 = 10_000;

/// M6.1479: the pixel aspect ratio Adobe gives the pixels of a DVD frame of `frame` pixels that is 16:9 when `wide`,
/// in ten-thousandths: NTSC's 0.9091 and 1.2121, PAL's 1.0940 and 1.4587 (docs/encore-behavior.md 9.122). M6.1485
/// (9.124): an HD frame's (1920 x 1080, 1280 x 720) are square, whatever `wide` says. `None` for another frame.
fn adobe_pixel(frame: (u16, u16), wide: bool) -> Option<u128> {
    match (frame, wide) {
        ((720, 480), false) => Some(9091),
        ((720, 480), true) => Some(12_121),
        ((720, 576), false) => Some(10_940),
        ((720, 576), true) => Some(14_587),
        ((1920, 1080) | (1280, 720), _) => Some(ADOBE_PIXEL_UNIT),
        _ => None,
    }
}

/// The largest common divisor of `a` and `b` (`a` when `b` is 0).
fn common_divisor(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// M6.1479: where Encore CS6 fits a document of `canvas` square pixels in a DVD frame of `frame` pixels that is 16:9
/// when `wide` (docs/encore-behavior.md 9.115, 9.122): at its own shape in the middle of a box as wide as the frame
/// shows, rounded down (720 x [`adobe_pixel`]: 654, 872, 787, 1050), and as high as the frame. As its left, top,
/// width and height in the frame's pixels and their denominator, in lowest terms: a 720 x 480 one 719.39 x 436 from
/// (0.30, 22) on a 4:3 NTSC frame, an 800 x 576 one 719.38 x 566.64 from (0.31, 4.68) on a 4:3 PAL frame. M6.1485
/// (9.124): on an HD frame the box is the frame (a 1366 x 768 one 1280 x 719.65 from (0, 0.18) on 1280 x 720). `None`
/// on another frame, for an empty canvas, or when they do not fit in 64 bits.
fn encore_place(canvas: (u32, u32), frame: (u16, u16), wide: bool) -> Option<[u64; 5]> {
    let aspect = adobe_pixel(frame, wide)?;
    let (frame_w, frame_h) = (u128::from(frame.0), u128::from(frame.1));
    let (canvas_w, canvas_h) = (u128::from(canvas.0), u128::from(canvas.1));
    if canvas_w == 0 || canvas_h == 0 {
        return None;
    }
    // The box's width in square pixels, its height the frame's lines.
    let shown = frame_w * aspect / ADOBE_PIXEL_UNIT;
    // Over `denominator`: the width (the shown width over the pixel aspect ratio) and the height in the frame.
    let (denominator, width, height) = if canvas_w * frame_h > shown * canvas_h {
        // Wider than the box: across the whole of it, `shown x canvas_h / canvas_w` high.
        (
            2 * aspect * canvas_w,
            2 * shown * ADOBE_PIXEL_UNIT * canvas_w,
            2 * shown * canvas_h * aspect,
        )
    } else {
        // The frame's height, `frame_h x canvas_w / canvas_h` shown wide.
        let denominator = 2 * canvas_h * aspect;
        (
            denominator,
            2 * frame_h * canvas_w * ADOBE_PIXEL_UNIT,
            frame_h * denominator,
        )
    };
    // Both differences are even: every term above is twice something.
    let left = (frame_w * denominator).checked_sub(width)? / 2;
    let top = (frame_h * denominator).checked_sub(height)? / 2;
    let common = [left, top, width, height]
        .into_iter()
        .fold(denominator, common_divisor)
        .max(1);
    let terms = [left, top, width, height, denominator].map(|term| u64::try_from(term / common));
    let [Ok(left), Ok(top), Ok(width), Ok(height), Ok(denominator)] = terms else {
        return None;
    };
    Some([left, top, width, height, denominator])
}

/// M6.1479: the pixels of a frame of `frame` pixels that Encore draws a document's picture in when it fits it at
/// `place` ([`encore_place`]): those whose left (top) edge is at or past the place's and before its end, the first
/// the place's left rounded up and the last before its end rounded up (an end of exactly 458 lines draws to line
/// 457), at least one, inside the frame.
fn place_rect([left, top, width, height, denominator]: [u64; 5], frame: (u16, u16)) -> Rect {
    let denominator = u128::from(denominator.max(1));
    let up = |numerator: u128| numerator.div_ceil(denominator);
    let span = |start: u64, length: u64, size: u16| -> (u16, u16) {
        let size = u128::from(size.max(1));
        let first = up(u128::from(start)).min(size - 1);
        let end = up(u128::from(start) + u128::from(length))
            .max(first + 1)
            .min(size);
        (
            u16::try_from(first).unwrap_or(0),
            u16::try_from(end - first).unwrap_or(1),
        )
    };
    let (x, w) = span(left, width, frame.0);
    let (y, h) = span(top, height, frame.1);
    Rect { x, y, w, h }
}

/// The widest canvas (or highest) whose every edge [`place_moves_edges`] compares; a larger one keeps its exact place.
const MAX_COMPARED_EDGES: u32 = 1 << 16;

/// M6.1479: whether `fit`'s canvas puts an edge of some place (a canvas pixel's left or top, or the canvas's end)
/// elsewhere in a frame of `frame` pixels by its exact `place` than by its rect, as a button's.
fn place_moves_edges(fit: &PsdFit, place: [u64; 5], frame: (u16, u16)) -> bool {
    let [canvas_w, canvas_h] = fit.canvas;
    if canvas_w > MAX_COMPARED_EDGES || canvas_h > MAX_COMPARED_EDGES {
        return true;
    }
    let canvas = (canvas_w, canvas_h);
    let by_rect = CanvasPlace::new(canvas, frame, Some(fit));
    let exact = PsdFit {
        exact_place: Some(place),
        ..*fit
    };
    let by_place = CanvasPlace::new(canvas, frame, Some(&exact));
    (0..=canvas_w).any(|x| by_rect.x(x, true) != by_place.x(x, true))
        || (0..=canvas_h).any(|y| by_rect.y(y, true) != by_place.y(y, true))
}

/// M6.1289: the shape (width to height) of the picture of a document of a DVD frame's size (720 x 480 or 720 x 576)
/// that states that frame's own pixels: 4:3 or 16:9, as it lies over the whole of a 4:3 or 16:9 DVD frame. `None` for
/// another document.
fn dvd_picture(canvas: (u32, u32), pixel: Option<(u32, u32)>) -> Option<(u128, u128)> {
    pixel?;
    let frame = [(720, 480), (720, 576)]
        .into_iter()
        .find(|frame: &(u16, u16)| canvas == (u32::from(frame.0), u32::from(frame.1)))?;
    if fit_document(canvas, pixel, frame, true).fills(frame) {
        Some((16, 9))
    } else if fit_document(canvas, pixel, frame, false).fills(frame) {
        Some((4, 3))
    } else {
        None
    }
}

/// How places on a menu's layered document map into the menu's frame (M6.1285): its canvas over
/// [`PsdFit::rect`] when the menu has one, else over the whole frame (stretched, as before). Each place is the canvas
/// place scaled by the rect's share of the canvas, from the rect's corner: each of its edges to the nearest pixel for a
/// fit made since M6.1366 ([`PsdFit::nearest`]), else its corner and size rounded down, as the stretched one was. A
/// button's place across goes by the canvas's exact width when the fit has one ([`PsdFit::exact_width`]), and both
/// ways by its exact place when it has that ([`PsdFit::exact_place`], M6.1479).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasPlace {
    canvas: (u32, u32),
    frame: (u16, u16),
    rect: Rect,
    nearest: bool,
    /// The canvas's exact width in the frame, numerator and denominator (M6.1366).
    exact: Option<(u128, u128)>,
    /// The canvas's exact place in the frame: left, top, width, height and their denominator (M6.1479).
    place: Option<[u128; 5]>,
}

/// `fit`'s exact width ([`PsdFit::exact_width`]) as numerator and denominator, when it is within a pixel of the width
/// of its rect and inside a frame of `frame` pixels (one damaged or made for another frame is not used).
fn exact_width(fit: &PsdFit, frame: (u16, u16)) -> Option<(u128, u128)> {
    let [numerator, denominator] = fit.exact_width?;
    let (numerator, denominator) = (u128::from(numerator), u128::from(denominator));
    let near = denominator > 0
        && numerator.abs_diff(u128::from(fit.rect.w) * denominator) <= denominator
        && numerator <= u128::from(frame.0) * denominator;
    near.then_some((numerator, denominator))
}

/// `fit`'s exact place ([`PsdFit::exact_place`]), when each of its edges is within a pixel of its rect's and it lies
/// inside a frame of `frame` pixels (one damaged or made for another frame is not used).
fn exact_place(fit: &PsdFit, frame: (u16, u16)) -> Option<[u128; 5]> {
    let place = fit.exact_place?.map(u128::from);
    let [left, top, width, height, denominator] = place;
    let near = |start: u128, length: u128, rect_start: u16, rect_length: u16, size: u16| {
        let end = start + length;
        let rect_end = u128::from(rect_start) + u128::from(rect_length);
        start.abs_diff(u128::from(rect_start) * denominator) <= denominator
            && end.abs_diff(rect_end * denominator) <= denominator
            && end <= u128::from(size) * denominator
    };
    let rect = fit.rect;
    (denominator > 0
        && near(left, width, rect.x, rect.w, frame.0)
        && near(top, height, rect.y, rect.h, frame.1))
    .then_some(place)
}

impl CanvasPlace {
    /// A canvas of `canvas` pixels in a frame of `frame` pixels, over `fit`'s rect (the whole frame without one, or
    /// for one that does not lie inside the frame).
    #[must_use]
    pub fn new(canvas: (u32, u32), frame: (u16, u16), fit: Option<&PsdFit>) -> Self {
        let rect = rect_in(fit, frame);
        // A fit that does not lie in the frame stretches the document as before.
        let nearest = fit.is_some_and(|fit| fit.nearest && fit.rect == rect);
        Self {
            canvas,
            frame,
            rect,
            nearest,
            exact: fit
                .filter(|_| nearest)
                .and_then(|fit| exact_width(fit, frame)),
            place: fit
                .filter(|_| nearest)
                .and_then(|fit| exact_place(fit, frame)),
        }
    }

    /// The canvas of `menu`'s layered document, `canvas` pixels, in its frame of `frame` pixels ([`Menu::psd_fit`]).
    #[must_use]
    pub fn of(menu: &Menu, canvas: (u32, u32), frame: (u16, u16)) -> Self {
        Self::new(canvas, frame, menu.psd_fit.as_ref())
    }

    /// Where the whole canvas lies in the frame.
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The frame's size.
    #[must_use]
    pub fn frame(&self) -> (u16, u16) {
        self.frame
    }

    /// The canvas's size.
    #[must_use]
    pub fn canvas(&self) -> (u32, u32) {
        self.canvas
    }

    /// Whether the canvas lies over the whole frame.
    #[must_use]
    pub fn fills_frame(&self) -> bool {
        self.rect == whole(self.frame)
    }

    /// A length of `value` canvas pixels across (`across`) or down, in frame pixels: rounded down, or to the nearest
    /// (halves up) when `nearest`.
    fn scaled(&self, value: u32, across: bool, nearest: bool) -> u16 {
        let (to, from) = if across {
            (self.rect.w, self.canvas.0)
        } else {
            (self.rect.h, self.canvas.1)
        };
        let from = u64::from(from.max(1));
        let half = if nearest { from / 2 } else { 0 };
        let scaled = (u64::from(value) * u64::from(to) + half) / from;
        u16::try_from(scaled).unwrap_or(u16::MAX)
    }

    /// A length of `value` canvas pixels across (`across`) or down, in frame pixels, rounded down.
    fn length(&self, value: u32, across: bool) -> u16 {
        self.scaled(value, across, false)
    }

    /// The frame's place of `value` on the canvas across it (`across`) or down, by the canvas's exact place, when the
    /// fit has one (M6.1479): `start + value x length / canvas` over the place's denominator, halves up. The place lies
    /// in the frame (`exact_place`), so nothing here passes 2^115.
    fn by_place(&self, value: u32, across: bool) -> Option<u16> {
        let [left, top, width, height, denominator] = self.place?;
        let (start, length, canvas) = if across {
            (left, width, self.canvas.0)
        } else {
            (top, height, self.canvas.1)
        };
        let canvas = u128::from(canvas.max(1));
        let edge = (2 * (start * canvas + u128::from(value) * length) + canvas * denominator)
            / (2 * canvas * denominator);
        Some(u16::try_from(edge).unwrap_or(u16::MAX))
    }

    /// The frame's x of the canvas's `x`: by the canvas's exact place or width, when `exact` and the fit has one.
    fn x(&self, x: u32, exact: bool) -> u16 {
        if let Some(edge) = self.by_place(x, true).filter(|_| exact) {
            return edge;
        }
        if let Some((numerator, denominator)) = self.exact.filter(|_| exact) {
            // (frame - numerator / denominator) / 2 + x numerator / (denominator canvas), halves up; numerator is no
            // more than frame x denominator (`exact_width`) and nothing here passes 2^113.
            let canvas = u128::from(self.canvas.0.max(1));
            let left = (u128::from(self.frame.0) * denominator - numerator) * canvas;
            let edge = (left + 2 * u128::from(x) * numerator + canvas * denominator)
                / (2 * canvas * denominator);
            return u16::try_from(edge).unwrap_or(u16::MAX);
        }
        self.rect
            .x
            .saturating_add(self.scaled(x, true, self.nearest))
    }

    /// The frame's y of the canvas's `y`: by the canvas's exact place, when `exact` and the fit has one.
    fn y(&self, y: u32, exact: bool) -> u16 {
        if let Some(edge) = self.by_place(y, false).filter(|_| exact) {
            return edge;
        }
        self.rect
            .y
            .saturating_add(self.scaled(y, false, self.nearest))
    }

    /// The frame's width and height of a place on the canvas at (`x`, `y`) `w` by `h`: its edges' distance when they
    /// go to the nearest pixel (by the exact place or width when `exact`), else its size rounded down.
    fn size(&self, [x, y, w, h]: [u32; 4], exact: bool) -> (u16, u16) {
        if self.nearest {
            (
                self.x(x.saturating_add(w), exact)
                    .saturating_sub(self.x(x, exact)),
                self.y(y.saturating_add(h), exact)
                    .saturating_sub(self.y(y, exact)),
            )
        } else {
            (self.length(w, true), self.length(h, false))
        }
    }

    /// A place on the canvas (x, y, width, height) in the frame, at least a pixel a side (a button set's or its video
    /// frame's place drawn where the PSD has it).
    #[must_use]
    pub fn to_frame(&self, place: [u32; 4]) -> Rect {
        let [x, y, ..] = place;
        let (w, h) = self.size(place, false);
        Rect {
            x: self.x(x, false),
            y: self.y(y, false),
            w: w.max(1),
            h: h.max(1),
        }
    }

    /// The rectangle of a button made from a PSD button set at `bounds` on the canvas (x, y, width, height): its place
    /// in the frame (by the canvas's exact place, [`PsdFit::exact_place`], or across by its exact width,
    /// [`PsdFit::exact_width`]), at least 8 pixels a side, inside the frame.
    #[must_use]
    pub fn button_rect(&self, bounds: [u32; 4]) -> Rect {
        let [x, y, ..] = bounds;
        let (frame_w, frame_h) = self.frame;
        let (w, h) = self.size(bounds, true);
        let x = self.x(x, true).min(frame_w.saturating_sub(8));
        let y = self.y(y, true).min(frame_h.saturating_sub(8));
        let w = w.max(8).min(frame_w.saturating_sub(x));
        let h = h.max(8).min(frame_h.saturating_sub(y));
        Rect { x, y, w, h }
    }

    /// The map of the frame's places onto the canvas's, as `[a, b, c, d, e, f]` taking (x, y) to
    /// (a x + c y + e, b x + d y + f).
    #[must_use]
    pub fn frame_to_canvas(&self) -> [f64; 6] {
        let kx = f64::from(self.canvas.0) / f64::from(self.rect.w.max(1));
        let ky = f64::from(self.canvas.1) / f64::from(self.rect.h.max(1));
        [
            kx,
            0.0,
            0.0,
            ky,
            -f64::from(self.rect.x) * kx,
            -f64::from(self.rect.y) * ky,
        ]
    }

    /// The map of the frame's places onto the canvas's for a button's ([`Self::button_rect`]), as
    /// [`Self::frame_to_canvas`]: by the canvas's exact place (M6.1479) or exact width (M6.1366) when the fit has one,
    /// so that a button moved and written back to the canvas comes back where it was moved; else by its rect.
    #[must_use]
    pub fn button_to_canvas(&self) -> [f64; 6] {
        let [mut a, b, c, mut d, mut e, mut f] = self.frame_to_canvas();
        // Numerators and denominators of 64 bits (`exact_place`, `exact_width`) as f64, for a map that is f64.
        let real = |value: u128| value as f64;
        if let Some([left, top, width, height, denominator]) = self.place {
            let denominator = real(denominator);
            a = f64::from(self.canvas.0) * denominator / real(width.max(1));
            d = f64::from(self.canvas.1) * denominator / real(height.max(1));
            e = -real(left) / denominator * a;
            f = -real(top) / denominator * d;
        } else if let Some((numerator, denominator)) = self.exact {
            let width = real(numerator.max(1)) / real(denominator);
            a = f64::from(self.canvas.0) / width;
            e = -(f64::from(self.frame.0) - width) / 2.0 * a;
        }
        [a, b, c, d, e, f]
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CanvasPlace, PsdFit, bottom_picture_place, document_menu_wide, fit_document, frame_pixel,
        refit_for_aspect,
    };
    use crate::Rect;

    const NTSC: (u16, u16) = (720, 480);
    const PAL: (u16, u16) = (720, 576);
    const HD: (u16, u16) = (1920, 1080);

    fn rect(x: u16, y: u16, w: u16, h: u16) -> Rect {
        Rect { x, y, w, h }
    }

    /// M6.1479: how far each edge of where `fit` puts the canvas (its exact place when it has one: where Encore fits
    /// it before rounding, the rect taking the pixels it only partly covers; else its rect) lies from Encore's measured
    /// x, y, width and height (`NaN`: not measured), the largest.
    fn apart(fit: &PsdFit, [x, y, w, h]: [f64; 4]) -> f64 {
        let got = if let Some([left, top, width, height, denominator]) = fit.exact_place {
            let at = |numerator: u64| numerator as f64 / denominator as f64;
            [at(left), at(top), at(left + width), at(top + height)]
        } else {
            let Rect { x, y, w, h } = fit.rect;
            [x, y, x + w, y + h].map(f64::from)
        };
        got.into_iter()
            .zip([x, y, x + w, y + h])
            .filter(|(_, encore)| !encore.is_nan())
            .map(|(got, encore)| (got - encore).abs())
            .fold(0.0, f64::max)
    }

    /// M6.1285: the PSDs Encore CS6 was seen to fit (docs/encore-behavior.md 9.62) lie where it put them. M6.1479: those
    /// of square pixels where Encore draws their pictures (9.122), a pixel from where DiscCraft put them before (the
    /// middle 704 of a 4:3 frame from x 8, the 3:2 ones across the whole frame).
    #[test]
    fn a_psd_lies_where_encore_fits_it() {
        let cases = [
            // Square pixels of 4:3: 703.99 from x 8.00, so the pixels from x 9 to 711.
            ((640, 480), None, NTSC, false, rect(9, 0, 703, 480)),
            ((720, 540), None, NTSC, false, rect(9, 0, 703, 480)),
            // Square pixels of 3:2 (Photoshop states them): 719.39 wide from x 0.30, 436 high from y 22.
            ((720, 480), Some((1, 1)), NTSC, false, rect(1, 22, 719, 436)),
            // M6.1296: the frame's size, not saying: square pixels, as Encore put them (436 high from y 22, about 658
            // wide from x 31 on PAL, 594 wide from x 63 on 16:9). They were taken as the frame's own pixels before.
            ((720, 480), None, NTSC, false, rect(1, 22, 719, 436)),
            ((720, 576), None, PAL, false, rect(31, 0, 659, 576)),
            ((720, 480), None, NTSC, true, rect(63, 0, 595, 480)),
            // The frame's own pixels: the whole frame, as it is.
            (
                (720, 480),
                Some((10, 11)),
                NTSC,
                false,
                rect(0, 0, 720, 480),
            ),
            ((720, 480), Some((40, 33)), NTSC, true, rect(0, 0, 720, 480)),
            ((720, 480), Some((8, 9)), NTSC, false, rect(0, 0, 720, 480)),
            // A 16:9 PSD on a 4:3 menu: letterboxed, as a 16:9 slide is (720 x 360 from y 60).
            (
                (720, 480),
                Some((40, 33)),
                NTSC,
                false,
                rect(0, 60, 720, 360),
            ),
            // A 4:3 PSD on a 16:9 menu: 528 wide (from x 96.00, so 529 pixels), as a 4:3 slide is.
            ((640, 480), None, NTSC, true, rect(96, 0, 529, 480)),
            ((1920, 1080), None, NTSC, true, rect(8, 0, 705, 480)),
            // PAL: 702.01 from x 8.99, as Encore puts a 4:3 slide; its own 1.0940 pixels (128:117) fill it.
            ((640, 480), None, PAL, false, rect(9, 0, 703, 576)),
            ((768, 576), None, PAL, false, rect(9, 0, 703, 576)),
            (
                (720, 576),
                Some((128, 117)),
                PAL,
                false,
                rect(0, 0, 720, 576),
            ),
        ];
        for (canvas, pixel, frame, wide, expected) in cases {
            let fit = fit_document(canvas, pixel, frame, wide);
            assert_eq!(fit.rect, expected, "{canvas:?} {pixel:?} {frame:?} {wide}");
            assert_eq!(fit.canvas, [canvas.0, canvas.1]);
        }
    }

    /// M6.1479: a PSD of square pixels on a DVD menu lies over the pixels Encore CS6 draws its picture in
    /// (docs/encore-behavior.md 9.115, 9.122): in a box as wide as the frame shows by Adobe's pixel aspect ratio
    /// (0.9091, 1.2121; PAL's 1.0940, 1.4587) rounded down, from the pixel at or past its left edge to the last before
    /// its right (and so down). As the first and last pixels across and down that Encore drew (`None`: not read).
    #[test]
    fn a_psd_lies_over_the_pixels_encore_draws_its_picture_in() {
        type Pixels = (u16, u16);
        let cases: [((u32, u32), (u16, u16), bool, Pixels, Option<Pixels>); 16] = [
            ((640, 480), NTSC, false, (9, 711), Some((0, 479))),
            ((720, 540), NTSC, false, (9, 711), None),
            // Its last line ends at exactly 458.0: line 457 is the last.
            ((720, 480), NTSC, false, (1, 719), Some((22, 457))),
            ((722, 480), NTSC, false, (1, 719), Some((23, 457))),
            ((742, 480), NTSC, false, (1, 719), Some((29, 451))),
            ((760, 480), NTSC, true, (47, 673), None),
            // Its right edge at 690.005: pixel 690 too.
            ((800, 480), NTSC, true, (30, 690), None),
            ((850, 480), NTSC, true, (10, 710), None),
            ((854, 480), NTSC, true, (8, 712), None),
            ((862, 480), NTSC, true, (5, 715), None),
            ((960, 540), NTSC, true, (8, 712), None),
            ((1024, 576), NTSC, true, (8, 712), None),
            ((800, 576), PAL, false, (1, 719), Some((5, 571))),
            ((1100, 576), PAL, true, (1, 719), Some((14, 562))),
            ((760, 576), PAL, false, (13, 707), Some((0, 575))),
            // Encore drew one line less of 1900 x 1000, shrunk to less than half (to 468; docs/encore-behavior.md 10).
            ((1900, 1000), NTSC, true, (1, 719), Some((11, 469))),
        ];
        for (canvas, frame, wide, across, down) in cases {
            let fit = fit_document(canvas, None, frame, wide);
            let Rect { x, y, w, h } = fit.rect;
            assert_eq!((x, x + w - 1), across, "{canvas:?} {frame:?} {wide}");
            if let Some(down) = down {
                assert_eq!((y, y + h - 1), down, "{canvas:?} {frame:?} {wide}");
            }
            assert!(fit.nearest && fit.exact_width.is_none());
        }
        // Not measured (pixels Adobe states, HD): as before.
        assert_eq!(
            fit_document((720, 480), Some((40, 33)), NTSC, false).rect,
            rect(0, 60, 720, 360)
        );
        assert_eq!(
            fit_document((640, 480), None, HD, false).rect,
            rect(240, 0, 1440, 1080)
        );
    }

    /// M6.1479: the buttons of a PSD of square pixels on a DVD menu lie where Encore CS6 put their highlights
    /// (docs/encore-behavior.md 9.122): each edge at the place Encore fits the PSD at before rounding, to the nearest
    /// pixel. As Encore's x1, x2, y1, y2 (the ends one past the last pixel, x stopped at 719). Of the 36 edges of the
    /// 720 x 480 PSD, the two at exactly 76.5 Encore put at 76, where its other halves went up (DiscCraft: 77).
    #[test]
    fn a_square_psds_buttons_lie_where_encores_highlights_are() {
        let ntsc = [
            // Encore: y2 76 and y1 76 (exactly 76.5).
            ([0, 0, 60, 60], [0, 60, 22, 77]),
            ([100, 60, 61, 60], [100, 161, 77, 131]),
            ([200, 120, 62, 60], [200, 262, 131, 186]),
            ([300, 180, 63, 60], [300, 363, 186, 240]),
            ([400, 240, 64, 60], [400, 464, 240, 295]),
            ([500, 300, 65, 60], [500, 565, 295, 349]),
            ([600, 360, 66, 60], [600, 666, 349, 404]),
            ([660, 420, 60, 60], [660, 719, 404, 458]),
            ([15, 400, 30, 20], [15, 45, 385, 404]),
        ];
        let pal = [
            ([0, 0, 80, 50], [0, 72, 5, 54]),
            ([101, 70, 77, 51], [91, 160, 74, 124]),
            ([203, 150, 99, 52], [183, 272, 152, 203]),
            ([305, 230, 120, 53], [275, 382, 231, 283]),
            ([407, 310, 63, 54], [366, 423, 310, 363]),
            ([509, 390, 88, 55], [458, 537, 388, 442]),
            ([611, 470, 101, 56], [550, 641, 467, 522]),
            ([720, 526, 80, 50], [648, 719, 522, 571]),
        ];
        let pal_wide = [
            ([0, 0, 100, 50], [0, 66, 13, 61]),
            ([140, 70, 77, 51], [92, 142, 80, 129]),
            ([283, 150, 99, 52], [185, 250, 156, 206]),
            ([425, 230, 120, 53], [278, 357, 233, 283]),
            ([567, 310, 63, 54], [371, 412, 309, 361]),
            ([709, 390, 88, 55], [464, 522, 385, 438]),
            ([851, 470, 101, 56], [557, 623, 462, 515]),
            ([1000, 526, 100, 50], [654, 719, 515, 563]),
        ];
        let sets: [((u32, u32), (u16, u16), bool, &[([u32; 4], [u16; 4])]); 3] = [
            ((720, 480), NTSC, false, &ntsc),
            ((800, 576), PAL, false, &pal),
            ((1100, 576), PAL, true, &pal_wide),
        ];
        for (canvas, frame, wide, buttons) in sets {
            let fit = fit_document(canvas, None, frame, wide);
            assert!(fit.exact_place.is_some(), "{canvas:?}");
            let place = CanvasPlace::new(canvas, frame, Some(&fit));
            for &(bounds, encore) in buttons {
                let Rect { x, y, w, h } = place.button_rect(bounds);
                assert_eq!(
                    [x, (x + w).min(719), y, y + h],
                    encore,
                    "{canvas:?} {bounds:?}"
                );
            }
        }
    }

    /// M6.1485 (docs/encore-behavior.md 9.124): a PSD of square pixels on a Blu-ray menu's HD frame lies where Encore CS6
    /// puts it, as on a DVD frame (9.122) with the frame as its box: its picture over the pixels from the place's left
    /// rounded up to its end rounded up, its buttons (the IG's) at the place's edges to the nearest pixel. Each PSD's
    /// eight button sets as the measured ones were made, Encore's IG buttons as x, y, width, height.
    #[test]
    fn an_hd_menus_square_psd_lies_where_encore_puts_it() {
        // The sets of the measured PSDs: eight boxes down the canvas, the first at its corner, the last at the other.
        let sets = |(cw, ch): (u32, u32)| -> Vec<[u32; 4]> {
            (0..8_u32)
                .map(|i| {
                    let w = (cw / 12 + (i * 13) % 17).max(9);
                    let h = (ch / 14 + (i * 5) % 11).max(9);
                    let (x, y) = match i {
                        0 => (0, 0),
                        7 => (cw - w, ch - h),
                        _ => (
                            (i * (cw - cw / 10)) / 8 + (i * 7) % 5,
                            (i * (ch - ch / 10)) / 8 + (i * 3) % 4,
                        ),
                    };
                    [x, y, w, h]
                })
                .collect()
        };
        let cases: [((u32, u32), (u16, u16), Rect, [u16; 32]); 17] = [
            // Encore's 1920 x 1080 frame.
            (
                (850, 720),
                HD,
                rect(323, 0, 1275, 1080),
                [
                    323, 0, 105, 77, 468, 126, 125, 84, 615, 246, 119, 92, 753, 366, 113, 83, 900,
                    486, 107, 90, 1040, 612, 126, 81, 1185, 732, 120, 89, 1484, 1001, 114, 79,
                ],
            ),
            (
                (1100, 600),
                HD,
                rect(0, 17, 1920, 1047),
                [
                    0, 16, 159, 74, 218, 139, 182, 82, 438, 255, 175, 91, 649, 371, 168, 80, 869,
                    488, 161, 89, 1079, 610, 183, 78, 1299, 727, 176, 87, 1751, 987, 169, 77,
                ],
            ),
            (
                (720, 500),
                HD,
                rect(183, 0, 1555, 1080),
                [
                    182, 0, 130, 76, 362, 127, 157, 87, 541, 246, 149, 97, 709, 365, 141, 84, 889,
                    486, 131, 95, 1057, 613, 160, 83, 1236, 732, 152, 93, 1595, 1000, 143, 80,
                ],
            ),
            (
                (650, 480),
                HD,
                rect(229, 0, 1463, 1080),
                [
                    229, 0, 121, 77, 398, 128, 150, 88, 566, 248, 142, 99, 724, 367, 133, 85, 893,
                    486, 123, 97, 1050, 614, 153, 84, 1219, 734, 144, 94, 1556, 999, 135, 81,
                ],
            ),
            (
                (1100, 480),
                HD,
                rect(0, 122, 1920, 837),
                [
                    0, 121, 159, 59, 218, 221, 182, 68, 438, 313, 175, 77, 649, 406, 168, 66, 869,
                    498, 161, 75, 1079, 598, 183, 64, 1299, 690, 176, 73, 1751, 896, 169, 63,
                ],
            ),
            (
                (1000, 600),
                HD,
                rect(60, 0, 1800, 1080),
                [
                    60, 0, 149, 76, 265, 126, 173, 85, 472, 247, 166, 93, 668, 365, 159, 83, 875,
                    486, 152, 92, 1072, 612, 174, 81, 1279, 733, 167, 90, 1700, 1001, 160, 79,
                ],
            ),
            // Encore's 1280 x 720 frame (1366 x 768: Encore leaves the first column black, x 1 to 1279).
            (
                (960, 720),
                (1280, 720),
                rect(160, 0, 960, 720),
                [
                    160, 0, 80, 51, 270, 84, 93, 56, 380, 164, 89, 61, 485, 244, 85, 55, 595, 324,
                    81, 60, 700, 408, 94, 54, 810, 488, 90, 59, 1034, 667, 86, 53,
                ],
            ),
            (
                (900, 700),
                (1280, 720),
                rect(178, 0, 925, 720),
                [
                    177, 0, 77, 51, 283, 83, 91, 57, 389, 164, 86, 61, 490, 244, 82, 55, 597, 324,
                    78, 61, 698, 407, 91, 55, 804, 488, 87, 59, 1020, 667, 83, 53,
                ],
            ),
            (
                (1280, 950),
                (1280, 720),
                rect(155, 0, 971, 720),
                [
                    155, 0, 80, 51, 266, 83, 90, 54, 376, 163, 87, 58, 483, 243, 84, 54, 594, 324,
                    81, 57, 701, 407, 91, 53, 811, 487, 88, 57, 1040, 668, 85, 52,
                ],
            ),
            (
                (1700, 720),
                (1280, 720),
                rect(0, 89, 1280, 543),
                [
                    0, 89, 106, 38, 145, 152, 116, 42, 291, 212, 113, 46, 432, 273, 110, 41, 578,
                    333, 107, 45, 720, 396, 117, 41, 865, 456, 114, 45, 1169, 591, 111, 40,
                ],
            ),
            (
                (1366, 768),
                (1280, 720),
                rect(0, 1, 1280, 719),
                [
                    0, 0, 106, 51, 145, 84, 118, 55, 291, 164, 115, 60, 433, 244, 110, 54, 579,
                    324, 107, 59, 720, 408, 119, 53, 866, 488, 115, 58, 1168, 667, 112, 53,
                ],
            ),
            (
                (1100, 800),
                (1280, 720),
                rect(145, 0, 990, 720),
                [
                    145, 0, 82, 51, 258, 84, 93, 56, 371, 164, 90, 60, 480, 244, 86, 55, 593, 324,
                    83, 59, 701, 408, 95, 54, 815, 488, 91, 58, 1048, 667, 87, 53,
                ],
            ),
            // Encore's 1440 x 1080 frame (its buttons in 1920 x 1080; DiscCraft draws the picture on 1920 x 1080).
            (
                (1000, 1000),
                HD,
                rect(420, 0, 1080, 1080),
                [
                    420, 0, 90, 77, 543, 124, 104, 82, 667, 245, 100, 88, 785, 365, 95, 81, 909,
                    486, 91, 86, 1027, 610, 105, 80, 1151, 731, 101, 85, 1404, 1001, 96, 79,
                ],
            ),
            (
                (1200, 1000),
                HD,
                rect(312, 0, 1296, 1080),
                [
                    312, 0, 108, 77, 460, 124, 122, 82, 608, 245, 118, 88, 750, 365, 114, 81, 898,
                    486, 110, 86, 1041, 610, 123, 80, 1189, 731, 119, 85, 1494, 1001, 114, 79,
                ],
            ),
            (
                (1900, 720),
                HD,
                rect(0, 177, 1920, 727),
                [
                    0, 176, 160, 52, 217, 261, 173, 57, 436, 342, 168, 62, 649, 423, 164, 55, 867,
                    504, 161, 60, 1079, 589, 174, 54, 1298, 669, 169, 60, 1754, 850, 166, 54,
                ],
            ),
            (
                (3000, 2000),
                HD,
                rect(150, 0, 1620, 1080),
                [
                    150, 0, 135, 77, 333, 123, 142, 80, 517, 244, 140, 82, 697, 365, 138, 79, 881,
                    486, 135, 82, 1061, 609, 143, 78, 1245, 730, 140, 81, 1632, 1002, 138, 78,
                ],
            ),
            (
                (1440, 1080),
                HD,
                rect(240, 0, 1440, 1080),
                [
                    240, 0, 120, 77, 404, 124, 133, 82, 568, 245, 129, 87, 727, 365, 125, 81, 891,
                    486, 121, 86, 1050, 610, 134, 80, 1214, 731, 130, 85, 1554, 1001, 126, 79,
                ],
            ),
        ];
        for (canvas, frame, picture, encore) in cases {
            for wide in [false, true] {
                let fit = fit_document(canvas, None, frame, wide);
                assert_eq!(fit.rect, picture, "{canvas:?} {wide}");
                let place = CanvasPlace::new(canvas, frame, Some(&fit));
                for (bounds, encore) in sets(canvas).into_iter().zip(encore.chunks(4)) {
                    let Rect { x, y, w, h } = place.button_rect(bounds);
                    assert_eq!([x, y, w, h], encore, "{canvas:?} {bounds:?}");
                }
            }
        }
        // Where the exact place moves no edge it is not written (a 640 x 480 PSD lies 1440 wide from x 240).
        assert_eq!(fit_document((640, 480), None, HD, false).exact_place, None);
        assert!(
            fit_document((1366, 768), None, (1280, 720), false)
                .exact_place
                .is_some()
        );
    }

    /// M6.1289: a Blu-ray menu's HD frame of square pixels takes a document at its own shape, as Encore's Blu-ray menus
    /// were seen to (docs/encore-behavior.md 9.62), whatever the menu's 4:3 / 16:9; a menu made before (no fit) stays
    /// stretched over the frame.
    #[test]
    fn a_blu_ray_menu_fits_its_psd_at_its_own_shape() {
        const SQUARE: Option<(u32, u32)> = Some((1, 1));
        let pillar = rect(240, 0, 1440, 1080);
        let cases = [
            ((1920, 1080), None, rect(0, 0, 1920, 1080)),
            ((1024, 576), SQUARE, rect(0, 0, 1920, 1080)),
            ((640, 360), SQUARE, rect(0, 0, 1920, 1080)),
            ((1440, 1080), Some((4, 3)), rect(0, 0, 1920, 1080)),
            ((640, 480), None, pillar),
            ((768, 576), SQUARE, pillar),
            ((800, 600), SQUARE, pillar),
            ((960, 720), SQUARE, pillar),
            ((1440, 1080), SQUARE, pillar),
            ((2000, 1000), SQUARE, rect(0, 60, 1920, 960)),
            // A DVD frame's own pixels: its 4:3 or 16:9 picture.
            ((720, 480), Some((10, 11)), pillar),
            ((720, 480), Some((40, 33)), rect(0, 0, 1920, 1080)),
            ((720, 576), Some((128, 117)), pillar),
            // Square pixels of 3:2, stated or not.
            ((720, 480), SQUARE, rect(150, 0, 1620, 1080)),
            ((720, 480), None, rect(150, 0, 1620, 1080)),
        ];
        for (canvas, pixel, expected) in cases {
            for wide in [false, true] {
                let fit = fit_document(canvas, pixel, HD, wide);
                assert_eq!(fit.rect, expected, "{canvas:?} {pixel:?} {wide}");
            }
        }
        // Encore's 1280 x 720 menu of a 960 x 720 PSD: 960 wide from x 160.
        assert_eq!(
            fit_document((960, 720), None, (1280, 720), true).rect,
            rect(160, 0, 960, 720)
        );
        let canvas = (640, 480);
        assert!(CanvasPlace::new(canvas, HD, None).fills_frame());
    }

    /// M6.1285: the button of Encore's measured PSD (square pixels, 640 x 480, at (40, 40), 60 x 40) lies from x 52,
    /// 66 wide; without a fit the canvas is stretched over the frame as before. M6.1479: the picture over the pixels
    /// from x 9 to 711, and the map back by them.
    #[test]
    fn places_on_the_canvas_map_into_the_frame() {
        let fit = fit_document((640, 480), None, NTSC, false);
        let place = CanvasPlace::new((640, 480), NTSC, Some(&fit));
        assert_eq!(place.button_rect([40, 40, 60, 40]), rect(52, 40, 66, 40));
        assert_eq!(place.to_frame([0, 0, 640, 480]), rect(9, 0, 703, 480));
        let stretched = CanvasPlace::new((640, 480), NTSC, None);
        assert_eq!(
            stretched.button_rect([40, 40, 60, 40]),
            rect(45, 40, 67, 40)
        );
        assert!(stretched.fills_frame() && !place.fills_frame());
        // The map back, over the pixels the picture is drawn in: the frame's x 9 is the canvas's 0, and 712 its 640.
        let [a, _, _, d, e, f] = place.frame_to_canvas();
        assert!((a * 9.0 + e).abs() < 1e-9);
        assert!((a * 712.0 + e - 640.0).abs() < 1e-9);
        assert!((d * 40.0 + f - 40.0).abs() < 1e-9);
        // Square pixels of 3:2: (40, 40) at y 22 + 40 x 436 / 480, to 22 + 80 x 436 / 480 (72.7, the nearest 73).
        let fit = fit_document((720, 480), Some((1, 1)), NTSC, false);
        let place = CanvasPlace::new((720, 480), NTSC, Some(&fit));
        assert_eq!(place.button_rect([40, 40, 60, 40]), rect(40, 58, 60, 37));
        // A button at the canvas's edge stays inside the frame.
        assert_eq!(place.button_rect([719, 479, 60, 40]).x, 712);
        // M6.1479: a button's place maps back onto the canvas as it came from it (by the exact place, or M6.1366's
        // exact width), so a button moved and written back for editing comes back where it was moved; the picture's
        // map does not (640 x 480's 60 x 40 at (60, 40) lies from x 74, the picture's 59.2).
        let by_width = PsdFit {
            canvas: [854, 480],
            rect: rect(7, 0, 705, 480),
            nearest: true,
            exact_width: Some([3_895_879_680, 5_529_600]),
            exact_place: None,
        };
        for (canvas, frame, fit) in [
            (
                (640, 480),
                NTSC,
                fit_document((640, 480), None, NTSC, false),
            ),
            (
                (720, 480),
                NTSC,
                fit_document((720, 480), None, NTSC, false),
            ),
            ((800, 576), PAL, fit_document((800, 576), None, PAL, false)),
            ((854, 480), NTSC, by_width),
        ] {
            let place = CanvasPlace::new(canvas, frame, Some(&fit));
            let [a, _, _, d, e, f] = place.button_to_canvas();
            // Within the canvas, so the cast is exact.
            let back =
                |at: u16, scale: f64, offset: f64| (scale * f64::from(at) + offset).round() as u32;
            for bounds in [[60, 40, 60, 40], [0, 0, 77, 30], [401, 300, 101, 40]] {
                let moved = place.button_rect(bounds);
                let Rect { x, y, w, h } = moved;
                let (left, top) = (back(x, a, e), back(y, d, f));
                let (right, bottom) = (back(x + w, a, e), back(y + h, d, f));
                assert_eq!(
                    place.button_rect([left, top, right - left, bottom - top]),
                    moved,
                    "{canvas:?} {bounds:?}"
                );
            }
        }
        let fit = fit_document((640, 480), None, NTSC, false);
        let place = CanvasPlace::new((640, 480), NTSC, Some(&fit));
        let [a, _, _, _, e, _] = place.button_to_canvas();
        assert!((a * 74.0 + e - 60.0).abs() < 0.01);
        let [a, _, _, _, e, _] = place.frame_to_canvas();
        assert!((a * 74.0 + e - 59.17).abs() < 0.01);
    }

    /// M6.1366: a fit made now takes each edge of a place to the nearest pixel (halves up), where Encore CS6 put the
    /// highlights of a scaled PSD's buttons on a DVD and its buttons on a Blu-ray (docs/encore-behavior.md 9.99); a fit
    /// made before keeps rounding the corner and the size down, so its menus do not move. M6.1479: a DVD menu's PSD of
    /// square pixels by the place Encore fits it at before rounding (9.122), which gives the same highlights; the
    /// pictures on it by its rect, from x 1.
    #[test]
    fn places_go_to_the_nearest_pixel_as_encores_buttons() {
        // A 720 x 480 PSD of square pixels on a 4:3 DVD menu (436 high from y 22): Encore's highlights, x1..x2 and
        // y1..y2 a pixel past the last (the DVD's) and its SD Blu-ray buttons.
        let fit = fit_document((720, 480), None, NTSC, false);
        let place = CanvasPlace::new((720, 480), NTSC, Some(&fit));
        let cases = [
            ([101, 103, 199, 41], rect(101, 116, 199, 37)),
            ([100, 202, 200, 40], rect(100, 205, 200, 37)),
            ([310, 4, 180, 21], rect(310, 26, 180, 19)),
            // 294.5 goes down to 295.
            ([600, 300, 120, 40], rect(600, 295, 120, 36)),
            ([100, 440, 200, 40], rect(100, 422, 200, 36)),
            ([0, 0, 80, 30], rect(0, 22, 80, 27)),
            ([320, 295, 150, 105], rect(320, 290, 150, 95)),
            ([500, 202, 80, 40], rect(500, 205, 80, 37)),
        ];
        for (bounds, expected) in cases {
            assert_eq!(place.button_rect(bounds), expected, "{bounds:?}");
            // The pictures: down as the highlights, across over the 719 pixels from x 1.
            let picture = place.to_frame(bounds);
            assert_eq!(
                (picture.y, picture.h),
                (expected.y, expected.h),
                "{bounds:?}"
            );
            assert!(
                picture.x.abs_diff(expected.x) <= 1,
                "{bounds:?} {picture:?}"
            );
        }
        assert_eq!(place.to_frame([0, 0, 720, 480]), rect(1, 22, 719, 436));
        // Made before M6.1366: down, as it was (Encore's 116 to 153 was 115 to 152), over the whole width.
        let before = PsdFit {
            canvas: [720, 480],
            rect: rect(0, 22, 720, 436),
            nearest: false,
            exact_width: None,
            exact_place: None,
        };
        let place = CanvasPlace::new((720, 480), NTSC, Some(&before));
        assert_eq!(
            place.button_rect([101, 103, 199, 41]),
            rect(101, 115, 199, 37)
        );
        assert_eq!(
            place.button_rect([600, 300, 120, 40]),
            rect(600, 294, 120, 36)
        );
        // A 640 x 480 PSD on an HD Blu-ray menu (1440 x 1080 from x 240): Encore's buttons.
        let fit = fit_document((640, 480), None, HD, false);
        let place = CanvasPlace::new((640, 480), HD, Some(&fit));
        let cases = [
            ([105, 50, 200, 40], rect(476, 113, 450, 90)),
            ([101, 120, 199, 41], rect(467, 270, 448, 92)),
            ([103, 200, 77, 40], rect(472, 450, 173, 90)),
            ([585, 300, 55, 40], rect(1556, 675, 124, 90)),
            ([0, 440, 95, 40], rect(240, 990, 214, 90)),
            ([300, 200, 33, 40], rect(915, 450, 74, 90)),
            ([40, 40, 60, 40], rect(330, 90, 135, 90)),
        ];
        for (bounds, expected) in cases {
            assert_eq!(place.button_rect(bounds), expected, "{bounds:?}");
        }
        // Square pixels a little narrower than 16:9 on a 16:9 DVD menu: Encore's highlights go across by the canvas's
        // exact place (830 x 480: 684.76 from x 17.62; 854 x 480: 704.56 from x 7.72; M6.1366 by the exact width),
        // not by the picture's 685 from x 18 and 705 from x 8. Down, the canvas is the frame's.
        let wide = |canvas: (u32, u32)| {
            let fit = fit_document(canvas, None, NTSC, true);
            CanvasPlace::new(canvas, NTSC, Some(&fit))
        };
        let cases = [
            ((830, 480), [101, 101, 199, 41], rect(101, 101, 164, 41)),
            ((830, 480), [500, 300, 101, 41], rect(430, 300, 83, 41)),
            ((850, 480), [101, 101, 199, 41], rect(93, 101, 164, 41)),
            ((850, 480), [500, 300, 101, 41], rect(422, 300, 83, 41)),
            ((840, 480), [101, 101, 199, 41], rect(97, 101, 164, 41)),
            ((840, 480), [500, 300, 101, 41], rect(426, 300, 83, 41)),
            ((854, 480), [101, 51, 199, 41], rect(91, 51, 164, 41)),
            ((854, 480), [300, 120, 200, 40], rect(255, 120, 165, 40)),
            ((854, 480), [600, 200, 254, 40], rect(503, 200, 209, 40)),
            ((854, 480), [0, 300, 77, 40], rect(8, 300, 63, 40)),
            ((854, 480), [401, 300, 101, 40], rect(339, 300, 83, 40)),
        ];
        for (canvas, bounds, expected) in cases {
            assert_eq!(
                wide(canvas).button_rect(bounds),
                expected,
                "{canvas:?} {bounds:?}"
            );
        }
        // The pictures keep to the rect: 854 x 480's 705 from x 8 (M6.1479; from x 7 before).
        let place = wide((854, 480));
        assert_eq!(place.rect(), rect(8, 0, 705, 480));
        assert_eq!(place.to_frame([101, 51, 199, 41]), rect(91, 51, 165, 41));
        // An exact width or place that does not fit the rect (damaged) is not used.
        for exact in [[1, 0], [u64::MAX, 1], [700, 1]] {
            let damaged = PsdFit {
                exact_width: Some(exact),
                exact_place: None,
                ..fit_document((854, 480), None, NTSC, true)
            };
            let place = CanvasPlace::new((854, 480), NTSC, Some(&damaged));
            assert_eq!(place.button_rect([101, 51, 199, 41]), rect(91, 51, 165, 41));
        }
        for exact in [
            [93_560, 0, 8_540_000, 5_818_080, 0],
            [u64::MAX, 0, 8_540_000, 5_818_080, 12_121],
            [93_560, 0, u64::MAX, 5_818_080, 12_121],
            [93_560, 0, 8_540_000, 5_818_080, 1],
            [93_560, 0, 9_000_000, 5_818_080, 12_121],
            [93_560, 20_000, 8_540_000, 5_818_080, 12_121],
        ] {
            let damaged = PsdFit {
                exact_place: Some(exact),
                ..fit_document((854, 480), None, NTSC, true)
            };
            let place = CanvasPlace::new((854, 480), NTSC, Some(&damaged));
            assert_eq!(place.button_rect([101, 51, 199, 41]), rect(91, 51, 165, 41));
        }
        // A fit that does not lie in the frame stretches the canvas, rounding down as before.
        let outside = PsdFit {
            rect: rect(9, 0, 702, 576),
            ..fit_document((640, 480), None, NTSC, false)
        };
        let place = CanvasPlace::new((640, 480), NTSC, Some(&outside));
        assert_eq!(place, CanvasPlace::new((640, 480), NTSC, None));
    }

    /// A fit that does not lie inside the frame (made for a frame of more lines, or damaged) draws the document over
    /// the whole frame.
    #[test]
    fn a_fit_outside_the_frame_stretches_the_document() {
        let fit = PsdFit {
            canvas: [640, 480],
            rect: rect(9, 0, 702, 576),
            nearest: true,
            exact_width: None,
            exact_place: None,
        };
        let place = CanvasPlace::new((640, 480), NTSC, Some(&fit));
        assert_eq!(place, CanvasPlace::new((640, 480), NTSC, None));
        let huge = PsdFit {
            canvas: [640, 480],
            rect: rect(u16::MAX, 0, u16::MAX, 0),
            nearest: false,
            exact_width: None,
            exact_place: None,
        };
        assert!(CanvasPlace::new((640, 480), NTSC, Some(&huge)).fills_frame());
        assert_eq!(
            CanvasPlace::new((640, 480), PAL, Some(&fit)).rect(),
            fit.rect
        );
    }

    /// M6.1289: the aspect ratio Encore CS6 gave the menus of the PSDs it was seen to take in (docs/encore-behavior.md
    /// 9.62): by the nearest of its frames, not by the PSD's shape alone.
    #[test]
    fn a_psd_menu_takes_the_aspect_ratio_encore_gives_it() {
        const SQUARE: Option<(u32, u32)> = Some((1, 1));
        const WIDE: Option<(u32, u32)> = Some((40, 33));
        const NARROW: Option<(u32, u32)> = Some((10, 11));
        let cases = [
            // 480 lines of square pixels: 4:3 up to 744 wide, 16:9 from 748.
            ((640, 480), SQUARE, false),
            ((744, 480), SQUARE, false),
            ((748, 480), SQUARE, true),
            ((756, 480), SQUARE, true),
            ((864, 480), SQUARE, true),
            // The PSD's pixels count: 600 x 480 of 40:33 pixels (727 wide) is 4:3, 620 x 480 (752 wide) 16:9 ...
            ((600, 480), WIDE, false),
            ((620, 480), WIDE, true),
            ((660, 480), WIDE, true),
            ((704, 480), WIDE, true),
            ((820, 480), NARROW, false),
            ((840, 480), NARROW, true),
            // ... but within 10 of 640 x 480 it is 4:3.
            ((630, 480), WIDE, false),
            ((640, 480), WIDE, false),
            ((650, 480), WIDE, false),
            // The frame's size: by the frame's own pixels (1.05 is nearer 10:11 than 40:33).
            ((720, 480), NARROW, false),
            ((720, 480), WIDE, true),
            ((720, 480), Some((21, 20)), false),
            ((720, 480), SQUARE, false),
            // Not the shape: a small 16:9 picture makes a 4:3 menu, a large 4:3 one a 16:9 menu.
            ((640, 360), SQUARE, false),
            ((427, 240), SQUARE, false),
            ((600, 200), SQUARE, false),
            ((1000, 200), SQUARE, true),
            ((840, 540), SQUARE, false),
            ((860, 540), SQUARE, true),
            ((895, 600), SQUARE, false),
            ((900, 600), SQUARE, true),
            ((880, 640), SQUARE, false),
            ((900, 640), SQUARE, true),
            ((640, 720), SQUARE, false),
            ((840, 720), SQUARE, false),
            ((900, 720), SQUARE, true),
            ((960, 720), SQUARE, true),
            ((720, 486), SQUARE, false),
            ((872, 486), SQUARE, true),
            ((960, 540), SQUARE, true),
            ((1280, 1080), SQUARE, true),
            ((800, 800), SQUARE, false),
            ((900, 800), SQUARE, true),
            ((900, 900), SQUARE, true),
            ((1200, 1080), SQUARE, true),
            ((1440, 1080), SQUARE, true),
            ((1920, 1080), SQUARE, true),
            // PAL's sizes.
            ((768, 576), SQUARE, false),
            ((720, 576), Some((128, 117)), false),
            ((880, 576), SQUARE, false),
            ((900, 576), SQUARE, true),
            ((1024, 576), SQUARE, true),
            // Another size that does not state its pixels: square.
            ((784, 480), None, true),
            ((720, 576), None, false),
            // M6.1293: PAL's 768 x 576 is 4:3 whatever its pixels, as 640 x 480 is.
            ((768, 576), WIDE, false),
            ((768, 576), NARROW, false),
            // M6.1293's grid: where 4:3 ends moves with the height.
            ((700, 300), SQUARE, false),
            ((800, 300), SQUARE, true),
            ((700, 400), SQUARE, false),
            ((760, 400), SQUARE, true),
            ((746, 460), SQUARE, false),
            ((760, 460), SQUARE, true),
            ((800, 500), SQUARE, true),
            ((820, 520), SQUARE, false),
            ((824, 520), SQUARE, true),
            ((880, 560), SQUARE, false),
            ((900, 560), SQUARE, true),
            ((880, 700), SQUARE, false),
            ((900, 700), SQUARE, true),
            ((852, 720), SQUARE, false),
            ((860, 760), SQUARE, true),
            ((820, 800), SQUARE, false),
            ((840, 800), SQUARE, true),
            ((800, 900), SQUARE, false),
            ((840, 900), SQUARE, true),
            ((840, 1000), SQUARE, true),
            ((840, 1080), SQUARE, true),
            ((2000, 100), SQUARE, true),
        ];
        // Encore decides it the same way in an NTSC and a PAL project (M6.1293).
        for frame in [NTSC, PAL] {
            for (canvas, pixel, wide) in cases {
                // The frames' own sizes: by the frame's own pixels in its project, below.
                if canvas.0 == 720 && [480, 576].contains(&canvas.1) {
                    continue;
                }
                assert_eq!(
                    document_menu_wide(canvas, pixel, frame),
                    Some(wide),
                    "{canvas:?} {pixel:?} {frame:?}"
                );
            }
        }
        // The five of the 231 measured that the rule does not follow: Encore made 780 x 500 and 840 x 760 4:3, 856 x
        // 720, 860 x 720 and 800 x 1000 16:9.
        for (canvas, encore) in [
            ((780, 500), false),
            ((840, 760), false),
            ((856, 720), true),
            ((860, 720), true),
            ((800, 1000), true),
        ] {
            assert_eq!(
                document_menu_wide(canvas, SQUARE, NTSC),
                Some(!encore),
                "{canvas:?}"
            );
        }
        // M6.1296: the frame's size, not stating its pixels: square, so 4:3, as Encore makes it (the disc decided
        // before). An HD frame's menu: the disc decides.
        assert_eq!(document_menu_wide((720, 480), None, NTSC), Some(false));
        assert_eq!(document_menu_wide((720, 576), None, PAL), Some(false));
        assert_eq!(document_menu_wide((640, 480), SQUARE, HD), None);
        // PAL's frame: its own 128:117 pixels are 4:3, 512:351 16:9; M6.1293: square, 1.05 and 1.2 are 4:3 in a PAL
        // project, and NTSC's frame size there as in an NTSC project.
        for (canvas, pixel, wide) in [
            ((720, 576), Some((128, 117)), false),
            ((720, 576), Some((512, 351)), true),
            ((720, 576), SQUARE, false),
            ((720, 576), Some((21, 20)), false),
            ((720, 576), Some((6, 5)), false),
            ((720, 480), SQUARE, false),
            ((720, 480), NARROW, false),
            ((720, 480), WIDE, true),
        ] {
            assert_eq!(
                document_menu_wide(canvas, pixel, PAL),
                Some(wide),
                "{canvas:?} {pixel:?}"
            );
        }
    }

    /// M6.1289, M6.1293: when a DVD menu's aspect ratio changes, Encore keeps the PSDs of some sizes and pixels where
    /// they lie and fits the others anew at the new aspect ratio (docs/encore-behavior.md 9.62), moving what lies on them; a menu stretched
    /// over the frame (no fit) and a menu on an HD frame stay as they are.
    #[test]
    fn a_menu_changing_its_aspect_ratio_fits_its_psd_as_encore_does()
    -> Result<(), Box<dyn std::error::Error>> {
        const SQUARE: Option<(u32, u32)> = Some((1, 1));
        let menu_of = |canvas: (u32, u32), pixel, frame, wide: bool| crate::Menu {
            widescreen: wide,
            psd_fit: Some(fit_document(canvas, pixel, frame, wide)),
            ..crate::Menu::default()
        };
        // Kept where they lie (from 16:9 to 4:3, or from 4:3 to 16:9, as Encore made them).
        let kept = [
            ((960, 720), SQUARE, true),
            ((1920, 1080), SQUARE, true),
            ((1440, 1080), SQUARE, true),
            ((1280, 720), SQUARE, true),
            ((768, 576), SQUARE, false),
            ((720, 540), SQUARE, false),
            ((704, 480), Some((10, 11)), false),
            ((640, 360), SQUARE, false),
            ((640, 480), Some((40, 33)), false),
            ((640, 480), SQUARE, false),
            ((1024, 768), SQUARE, true),
            ((1280, 1080), SQUARE, true),
            ((720, 480), Some((10, 11)), false),
            ((720, 480), Some((40, 33)), true),
            // M6.1293: every PSD that states pixels that are not square, and the square ones outside the band.
            ((640, 480), Some((10, 11)), false),
            ((704, 480), Some((40, 33)), true),
            ((720, 540), Some((10, 11)), false),
            ((720, 576), Some((128, 117)), false),
            ((960, 720), Some((4, 3)), true),
            ((1440, 1080), Some((4, 3)), true),
            ((1280, 1080), Some((3, 2)), true),
            ((352, 480), SQUARE, false),
            ((600, 560), SQUARE, false),
            ((620, 600), SQUARE, false),
            ((640, 600), SQUARE, false),
            ((690, 518), SQUARE, false),
            ((700, 525), SQUARE, false),
            ((720, 534), SQUARE, false),
            ((720, 600), SQUARE, false),
            ((720, 700), SQUARE, false),
            ((740, 520), SQUARE, false),
            ((744, 558), SQUARE, false),
            ((760, 570), SQUARE, false),
            ((760, 620), SQUARE, false),
            ((780, 585), SQUARE, false),
            ((860, 780), SQUARE, true),
            ((900, 760), SQUARE, true),
            ((1200, 620), SQUARE, true),
            ((1280, 600), SQUARE, true),
            ((1400, 560), SQUARE, true),
            ((2048, 1080), SQUARE, true),
            ((2560, 1440), SQUARE, true),
        ];
        for (canvas, pixel, wide) in kept {
            let mut menu = menu_of(canvas, pixel, NTSC, wide);
            let before = menu.psd_fit;
            refit_for_aspect(&mut menu, pixel, NTSC, !wide);
            assert_eq!(menu.psd_fit, before, "{canvas:?} {pixel:?}");
        }
        // Fitted anew at the new aspect ratio, within a pixel and a half of where Encore put them (x, y, width, height;
        // M6.1479: by their edges).
        let refitted = [
            ((864, 480), SQUARE, true, [0.6, 58.44, 719.95, 363.19]),
            ((854, 480), SQUARE, true, [0.52, 56.43, 719.23, 367.26]),
            ((760, 480), SQUARE, true, [0.53, 33.47, 720.0, 413.23]),
            ((1024, 576), SQUARE, true, [0.65, 56.97, 720.0, 366.86]),
            ((1000, 600), SQUARE, true, [0.64, 43.47, 719.99, 393.29]),
            ((800, 600), SQUARE, false, [96.67, 0.0, 528.0, 480.0]),
            ((740, 480), SQUARE, false, [54.97, 0.0, 610.77, 480.0]),
            ((720, 480), SQUARE, false, [63.29, 0.16, 594.14, 480.0]),
            ((853, 480), SQUARE, true, [0.59, 55.98, 719.18, 368.01]),
            ((960, 540), SQUARE, true, [0.63, 55.87, 720.0, 367.92]),
            ((864, 486), SQUARE, true, [0.58, 55.71, 720.0, 368.05]),
            ((872, 486), SQUARE, true, [0.6, 57.39, 719.96, 364.74]),
            ((720, 576), SQUARE, false, [112.7, 0.0, 495.86, 480.0]),
            ((720, 486), SQUARE, false, [67.06, 0.0, 586.68, 480.0]),
        ];
        for (canvas, pixel, wide, encore) in refitted {
            let mut menu = menu_of(canvas, pixel, NTSC, wide);
            refit_for_aspect(&mut menu, pixel, NTSC, !wide);
            let anew = fit_document(canvas, pixel, NTSC, !wide);
            assert_eq!(menu.psd_fit, Some(anew), "{canvas:?}");
            let apart = apart(&anew, encore);
            assert!(apart <= 1.5, "{canvas:?} {anew:?} {encore:?} {apart}");
        }
        // M6.1293: the other square PSDs Encore fitted anew, both ways.
        let moved = [
            (660, 400),
            (700, 420),
            (680, 480),
            (680, 510),
            (720, 440),
            (768, 432),
            (800, 450),
            (700, 560),
            (704, 576),
            (820, 615),
            (800, 650),
            (960, 640),
            (1024, 600),
            (1024, 620),
            (1030, 576),
            (1060, 576),
            (1100, 600),
            (1150, 600),
        ];
        for canvas in moved {
            for wide in [false, true] {
                let mut menu = menu_of(canvas, SQUARE, NTSC, wide);
                refit_for_aspect(&mut menu, SQUARE, NTSC, !wide);
                let anew = fit_document(canvas, SQUARE, NTSC, !wide);
                assert_eq!(menu.psd_fit, Some(anew), "{canvas:?} {wide}");
                assert_ne!(
                    Some(anew),
                    menu_of(canvas, SQUARE, NTSC, wide).psd_fit,
                    "{canvas:?}"
                );
            }
        }
        // What lies on the PSD moves with it: a button over the PSD's top left quarter stays over it, within a pixel.
        let mut project = crate::model::Project::default();
        let id = project.add_menu(None)?;
        let _ = project.add_button(id, "A".to_owned(), None, crate::Link::Stop)?;
        let menu = project.menu_mut(id).ok_or("menu")?;
        let quarter = [0, 0, 432, 240];
        let fit = fit_document((864, 480), SQUARE, NTSC, true);
        menu.widescreen = true;
        menu.psd_fit = Some(fit);
        if let Some(button) = menu.buttons.first_mut() {
            button.set_rect(CanvasPlace::new((864, 480), NTSC, Some(&fit)).to_frame(quarter));
        }
        refit_for_aspect(menu, SQUARE, NTSC, false);
        let place = CanvasPlace::of(menu, (864, 480), NTSC).to_frame(quarter);
        assert_eq!(place, rect(1, 59, 360, 182));
        let moved = menu.buttons.first().map(|b| b.rect).ok_or("button")?;
        for (got, want) in [
            (moved.x, place.x),
            (moved.y, place.y),
            (moved.w, place.w),
            (moved.h, place.h),
        ] {
            assert!(got.abs_diff(want) <= 1, "{moved:?} {place:?}");
        }
        // Stretched, or on HD: as it is. The same aspect ratio: nothing to do.
        let mut stretched = crate::Menu {
            widescreen: true,
            ..crate::Menu::default()
        };
        refit_for_aspect(&mut stretched, SQUARE, NTSC, false);
        assert_eq!(stretched.psd_fit, None);
        let mut hd = menu_of((640, 480), SQUARE, HD, false);
        let before = hd.psd_fit;
        refit_for_aspect(&mut hd, SQUARE, HD, true);
        assert_eq!(hd.psd_fit, before);
        let mut same = menu_of((864, 480), SQUARE, NTSC, true);
        let before = same.psd_fit;
        refit_for_aspect(&mut same, SQUARE, NTSC, true);
        assert_eq!(same.psd_fit, before);
        // M6.1296: a 720 x 480 PSD that states no pixels, taken in before as one of the frame's pixels (over the whole
        // frame), stays there; taken in now (square pixels, 436 high from y 22), it is fitted anew as Encore fitted
        // it (594 wide from x 63 on 16:9).
        let whole = PsdFit {
            canvas: [720, 480],
            rect: rect(0, 0, 720, 480),
            nearest: false,
            exact_width: None,
            exact_place: None,
        };
        let mut before = crate::Menu {
            psd_fit: Some(whole),
            ..crate::Menu::default()
        };
        refit_for_aspect(&mut before, None, NTSC, true);
        assert_eq!(before.psd_fit, Some(whole));
        let mut now = menu_of((720, 480), None, NTSC, false);
        assert_eq!(now.psd_fit.map(|fit| fit.rect), Some(rect(1, 22, 719, 436)));
        refit_for_aspect(&mut now, None, NTSC, true);
        assert_eq!(now.psd_fit.map(|fit| fit.rect), Some(rect(63, 0, 595, 480)));
        Ok(())
    }

    /// M6.1341: Encore CS6 in a PAL DVD project (docs/encore-behavior.md 9.88). 29 PSDs of square pixels take the
    /// aspect ratio they take in an NTSC project, lie where Encore put them, and keep their place or are fitted anew
    /// when the aspect ratio changes as in NTSC, within a pixel and a half. The five the aspect ratio rule does not
    /// follow (as in NTSC) and 840 x 760, which Encore fits anew though it is outside the band (in NTSC too), are
    /// kept as they differ.
    #[test]
    fn a_pal_menu_takes_and_changes_its_aspect_ratio_as_encores() {
        const SQUARE: Option<(u32, u32)> = Some((1, 1));
        // Not read.
        const N: f64 = f64::NAN;
        type Place = [f64; 4];
        // The PSD, the aspect ratio Encore gave it (16:9: true), where it lay (x, y, width, height) and where it lay
        // after the change (`None`: where it was).
        let cases: [((u32, u32), bool, Place, Option<Place>); 29] = [
            ((640, 480), false, [9.70, N, 701.38, N], None),
            (
                (720, 480),
                false,
                [1.00, 25.54, 718.87, 524.88],
                Some([64.59, N, 592.0, N]),
            ),
            (
                (720, 576),
                false,
                [31.39, N, 658.30, N],
                Some([113.5, N, 494.16, N]),
            ),
            ((768, 576), false, [9.65, N, 701.79, N], None),
            (
                (1024, 576),
                true,
                [9.24, N, 702.83, N],
                Some([N, 66.72, N, 442.61]),
            ),
            (
                (853, 480),
                true,
                [8.93, N, 702.50, N],
                Some([N, 66.50, N, 443.01]),
            ),
            (
                (800, 600),
                false,
                [9.65, N, 701.83, N],
                Some([97.08, N, 527.18, N]),
            ),
            ((960, 720), true, [96.73, N, 528.0, N], None),
            ((720, 700), false, [89.78, N, 541.70, N], None),
            ((1000, 750), true, [96.74, N, 528.0, N], None),
            ((900, 760), true, [127.03, N, 467.43, N], None),
            (
                (1150, 600),
                true,
                [N, 14.10, N, 547.91],
                Some([N, 82.84, N, 410.53]),
            ),
            ((1200, 620), true, [N, 16.44, N, 542.73], None),
            ((620, 600), false, [88.21, N, 544.03, N], None),
            ((740, 520), false, [N, 11.71, N, 552.58], None),
            (
                (700, 560),
                false,
                [31.07, N, 658.49, N],
                Some([113.11, N, 494.35, N]),
            ),
            ((760, 570), false, [9.65, N, 701.75, N], None),
            ((1024, 768), true, [96.76, N, 527.94, N], None),
            ((1280, 720), true, [8.74, N, 703.93, N], None),
            (
                (660, 400),
                false,
                [N, 49.54, N, 476.93],
                Some([34.24, N, 651.88, N]),
            ),
            ((640, 360), false, [1.30, 66.47, 718.14, 442.65], None),
            ((1300, 620), true, [N, 37.35, N, 501.03], None),
            ((900, 700), true, [107.02, N, 507.34, N], None),
            ((1100, 740), true, [67.51, N, 586.35, N], None),
            (
                (780, 500),
                false,
                [N, 35.17, N, 504.96],
                Some([52.40, N, 616.0, N]),
            ),
            (
                (840, 760),
                false,
                [69.51, N, 582.04, N],
                Some([141.95, N, 437.35, N]),
            ),
            ((856, 720), true, [125.80, N, 469.72, N], None),
            ((860, 720), true, [124.22, N, 471.72, N], None),
            ((800, 1000), true, [202.95, N, 315.71, N], None),
        ];
        // Within a pixel and a half, but two for three Encore put a little apart from the others (1280 x 720 704 wide
        // where 1024 x 576 is 703; 640 x 360 on 4:3 718 wide from x 1.3, as 720 x 480 is 719 from x 1; 1100 x 740
        // from x 67.5 where the middle is 66.8). M6.1479: by their edges, and the exact place where the fit has one.
        let near = |fit: PsdFit, encore: Place, what: (u32, u32)| {
            let far = [(1280, 720), (640, 360), (1100, 740)].contains(&what);
            let within = if far { 2.0 } else { 1.5 };
            let apart = apart(&fit, encore);
            assert!(apart <= within, "{what:?} {fit:?} {encore:?} {apart}");
        };
        let aspect_differs = [(780, 500), (840, 760), (856, 720), (860, 720), (800, 1000)];
        for (canvas, wide, before, after) in cases {
            let taken = document_menu_wide(canvas, SQUARE, PAL);
            if aspect_differs.contains(&canvas) {
                assert_eq!(taken, Some(!wide), "{canvas:?}");
            } else {
                assert_eq!(taken, Some(wide), "{canvas:?}");
            }
            let fit = fit_document(canvas, SQUARE, PAL, wide);
            near(fit, before, canvas);
            let mut menu = crate::Menu {
                widescreen: wide,
                psd_fit: Some(fit),
                ..crate::Menu::default()
            };
            refit_for_aspect(&mut menu, SQUARE, PAL, !wide);
            match after {
                // Encore fits 840 x 760 anew; DiscCraft keeps it where it lies (outside the band).
                Some(_) if canvas == (840, 760) => assert_eq!(menu.psd_fit, Some(fit)),
                Some(encore) => {
                    let anew = menu.psd_fit.unwrap_or(fit);
                    assert_ne!(anew, fit, "{canvas:?}");
                    near(anew, encore, canvas);
                }
                None => assert_eq!(menu.psd_fit, Some(fit), "{canvas:?}"),
            }
        }
    }

    /// M6.1296: the pixels a PSD of a menu's frame states: the DVD frame's own (as Encore's menu PSDs state them), square
    /// on an HD frame.
    #[test]
    fn a_frame_has_its_pixels() {
        assert_eq!(frame_pixel(NTSC, false), (10, 11));
        assert_eq!(frame_pixel(NTSC, true), (40, 33));
        assert_eq!(frame_pixel(PAL, false), (128, 117));
        assert_eq!(frame_pixel(PAL, true), (512, 351));
        assert_eq!(frame_pixel(HD, true), (1, 1));
        assert_eq!(frame_pixel((1280, 720), false), (1, 1));
        for (frame, wide) in [(NTSC, false), (NTSC, true), (PAL, false), (PAL, true)] {
            let pixel = Some(frame_pixel(frame, wide));
            let size = (u32::from(frame.0), u32::from(frame.1));
            assert!(
                fit_document(size, pixel, frame, wide).fills(frame),
                "{frame:?} {wide}"
            );
            assert_eq!(document_menu_wide(size, pixel, frame), Some(wide));
        }
    }

    /// M6.1293: a picture set in the place of a PSD menu's bottom layer lies at its own size and shape in the PSD's
    /// middle, one of its lines one of the PSD's, where Encore put it (within a pixel).
    #[test]
    fn a_picture_in_place_of_the_bottom_layer_lies_where_encore_puts_it() {
        let menu_of = |canvas: (u32, u32), pixel, wide: bool| crate::Menu {
            widescreen: wide,
            psd_fit: Some(fit_document(canvas, pixel, NTSC, wide)),
            ..crate::Menu::default()
        };
        // 1500 x 2000 on a 16:9 menu of a 1440 x 1080 PSD of 4:3 pixels: 550 wide from x 86, 250 of its lines 111.
        let menu = menu_of((1440, 1080), Some((4, 3)), true);
        let [x, _, w, h] = bottom_picture_place(&menu, (1440, 1080), (1500, 2000), None, NTSC);
        assert!(
            (w - 550.0).abs() <= 1.0 && (x - 86.0).abs() <= 1.0,
            "{x} {w}"
        );
        assert!((h / 2000.0 * 250.0 - 111.0).abs() <= 1.0, "{h}");
        // 1500 x 2000 on a 4:3 menu of a 640 x 480 PSD of square pixels: 206 frame pixels to 187.5 of its own across.
        let menu = menu_of((640, 480), Some((1, 1)), false);
        let [x, y, w, h] = bottom_picture_place(&menu, (640, 480), (1500, 2000), None, NTSC);
        assert!((w / 1500.0 * 187.5 - 206.0).abs() <= 1.0, "{w}");
        assert!((h - 2000.0).abs() < 1e-9);
        assert!((x + w / 2.0 - 360.0).abs() <= 0.5 && (y + h / 2.0 - 240.0).abs() <= 0.5);
        // 3000 x 2000 on a 16:9 menu of a 1920 x 1080 PSD: 137.5 to 375 across.
        let menu = menu_of((1920, 1080), Some((1, 1)), true);
        let [_, _, w, _] = bottom_picture_place(&menu, (1920, 1080), (3000, 2000), None, NTSC);
        assert!((w / 3000.0 * 375.0 - 137.5).abs() <= 1.0, "{w}");
        // A picture that states its pixels is as wide as it is shown; on an HD frame one pixel is one pixel.
        let menu = menu_of((720, 480), Some((10, 11)), false);
        let [_, _, w, h] =
            bottom_picture_place(&menu, (720, 480), (720, 480), Some((10, 11)), NTSC);
        assert!(
            (w - 720.0).abs() <= 0.5 && (h - 480.0).abs() < 1e-9,
            "{w} {h}"
        );
        let menu = crate::Menu {
            widescreen: true,
            psd_fit: Some(fit_document((1920, 1080), Some((1, 1)), HD, true)),
            ..crate::Menu::default()
        };
        let place = bottom_picture_place(&menu, (1920, 1080), (1000, 500), None, HD);
        assert_eq!(place, [460.0, 290.0, 1000.0, 500.0]);
    }

    /// A fit made before M6.1366 is written as it was (and read so: rounding down); one made since says it rounds to
    /// the nearest pixel. M6.1479: one made now (square pixels on a DVD menu) with the place Encore fits it at.
    #[test]
    fn a_fit_is_written_with_its_canvas() -> Result<(), serde_json::Error> {
        let fit = PsdFit {
            canvas: [640, 480],
            rect: rect(8, 0, 704, 480),
            nearest: false,
            exact_width: None,
            exact_place: None,
        };
        let json = serde_json::to_value(fit)?;
        assert_eq!(
            json,
            serde_json::json!({ "canvas": [640, 480], "rect": { "x": 8, "y": 0, "w": 704, "h": 480 } })
        );
        assert_eq!(serde_json::from_value::<PsdFit>(json)?, fit);
        // 703.99 from x 8.00 (72 760 / 9091).
        let anew = fit_document((640, 480), None, NTSC, false);
        assert_eq!(
            anew,
            PsdFit {
                rect: rect(9, 0, 703, 480),
                nearest: true,
                exact_place: Some([72_760, 0, 6_400_000, 4_363_680, 9091]),
                ..fit
            }
        );
        let json = serde_json::to_value(anew)?;
        assert_eq!(json.get("nearest"), Some(&serde_json::Value::Bool(true)));
        assert_eq!(json.get("exactWidth"), None);
        assert_eq!(
            json.get("exactPlace"),
            Some(&serde_json::json!([72_760, 0, 6_400_000, 4_363_680, 9091]))
        );
        assert_eq!(serde_json::from_value::<PsdFit>(json)?, anew);
        // M6.1366's exact width, for a PSD of pixels it states (bars at the sides: 640 x 480 of 40:33 pixels lies 640
        // wide on a 16:9 NTSC menu).
        let json = serde_json::to_value(fit_document((640, 480), Some((40, 33)), NTSC, true))?;
        assert_eq!(json.get("exactPlace"), None);
        assert!(json.get("exactWidth").is_some(), "{json}");
        Ok(())
    }
}
