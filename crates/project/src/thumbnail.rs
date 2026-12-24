//! Video thumbnails of buttons (Encore's `(%)` layer in a button's layer set): the area of a button that shows the
//! video its link plays. The still picture is the linked chapter's poster frame, or the chapter itself when it has
//! none; Encore stretches the whole frame over the area.

use crate::Tick;
use crate::ids::{AssetId, TimelineId};
use crate::link::Link;
use crate::menu::{Button, Menu, Rect};
use crate::model::{AssetKind, Project, Timeline};
use serde::{Deserialize, Serialize};

/// The fractions of [`ThumbnailArea`] count in this many parts of the button.
pub const THUMBNAIL_PARTS: u16 = 10_000;

/// Where a button's video thumbnail lies in the button: its left, top, width and height as fractions of the
/// button's rectangle in 1/[`THUMBNAIL_PARTS`], so it moves and scales with the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailArea {
    /// Left edge.
    pub x: u16,
    /// Top edge.
    pub y: u16,
    /// Width.
    pub w: u16,
    /// Height.
    pub h: u16,
}

impl ThumbnailArea {
    /// The whole button.
    pub const WHOLE: Self = Self {
        x: 0,
        y: 0,
        w: THUMBNAIL_PARTS,
        h: THUMBNAIL_PARTS,
    };

    /// `area` (a rectangle of the frame) as a part of `button`, clipped to the button. `None` when they do not
    /// overlap.
    pub fn within(button: Rect, area: Rect) -> Option<Self> {
        let (bx0, by0) = (u32::from(button.x), u32::from(button.y));
        let (bx1, by1) = (
            bx0.saturating_add(u32::from(button.w)),
            by0.saturating_add(u32::from(button.h)),
        );
        let x0 = u32::from(area.x).clamp(bx0, bx1);
        let y0 = u32::from(area.y).clamp(by0, by1);
        let x1 = u32::from(area.x)
            .saturating_add(u32::from(area.w))
            .clamp(bx0, bx1);
        let y1 = u32::from(area.y)
            .saturating_add(u32::from(area.h))
            .clamp(by0, by1);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let part = |value: u32, length: u16| -> u16 {
            let scaled =
                value.saturating_mul(u32::from(THUMBNAIL_PARTS)) / u32::from(length.max(1));
            u16::try_from(scaled.min(u32::from(THUMBNAIL_PARTS))).unwrap_or(THUMBNAIL_PARTS)
        };
        Some(Self {
            x: part(x0 - bx0, button.w),
            y: part(y0 - by0, button.h),
            w: part(x1 - x0, button.w).max(1),
            h: part(y1 - y0, button.h).max(1),
        })
    }

    /// The area in the frame for a button at `button`: inside the button and at least 1 x 1 (fractions out of
    /// range, as a hand-edited project may have, are clamped).
    pub fn rect_in(&self, button: Rect) -> Rect {
        let parts = u32::from(THUMBNAIL_PARTS);
        let scale = |part: u16, length: u16| -> u32 {
            u32::from(part.min(THUMBNAIL_PARTS)) * u32::from(length) / parts
        };
        let x = scale(self.x, button.w).min(u32::from(button.w.saturating_sub(1)));
        let y = scale(self.y, button.h).min(u32::from(button.h.saturating_sub(1)));
        let w = scale(self.w, button.w)
            .max(1)
            .min(u32::from(button.w).saturating_sub(x).max(1));
        let h = scale(self.h, button.h)
            .max(1)
            .min(u32::from(button.h).saturating_sub(y).max(1));
        // Each part is at most the button's side, a u16.
        let to_u16 = |value: u32| u16::try_from(value).unwrap_or(u16::MAX);
        Rect {
            x: button.x.saturating_add(to_u16(x)),
            y: button.y.saturating_add(to_u16(y)),
            w: to_u16(w),
            h: to_u16(h),
        }
    }
}

impl Button {
    /// The frame rectangle of the button's video thumbnail, when it has one.
    pub fn thumbnail_rect(&self) -> Option<Rect> {
        self.thumbnail.map(|area| area.rect_in(self.content_box()))
    }

    /// The box the button's own content (text, video thumbnail, subpicture) is laid out in and turned about: its
    /// [`Button::body`] placed by its rectangle, or the rectangle itself.
    pub fn content_box(&self) -> Rect {
        let Some(body) = self.body else {
            return self.rect;
        };
        let place = |start: u16, offset: i16| {
            u16::try_from((i32::from(start) + i32::from(offset)).max(0)).unwrap_or(u16::MAX)
        };
        Rect {
            x: place(self.rect.x, body.x),
            y: place(self.rect.y, body.y),
            w: body.w.max(1),
            h: body.h.max(1),
        }
    }

    /// Moves and resizes the button to `rect`, its content with it: a content box of its own (and the moved text and
    /// thumbnail) scale by the change of size, as Encore scales a button set's layers.
    pub fn set_rect(&mut self, rect: Rect) {
        let old = self.rect;
        if old.w != rect.w || old.h != rect.h {
            let sx = f32::from(rect.w) / f32::from(old.w.max(1));
            let sy = f32::from(rect.h) / f32::from(old.h.max(1));
            // Finite ratios of u16 sides; `as` saturates.
            let scaled = |value: i16, by: f32| (f32::from(value) * by).round() as i16;
            let side = |value: u16, by: f32| ((f32::from(value) * by).round() as u16).max(1);
            if let Some(body) = self.body.as_mut() {
                body.x = scaled(body.x, sx);
                body.y = scaled(body.y, sy);
                body.w = side(body.w, sx);
                body.h = side(body.h, sy);
            }
            if let Some(area) = self.subpicture.as_mut().and_then(|sub| sub.area.as_mut()) {
                area.x = scaled(area.x, sx);
                area.y = scaled(area.y, sy);
                area.w = side(area.w, sx);
                area.h = side(area.h, sy);
            }
            self.label_offset = [
                scaled(self.label_offset[0], sx),
                scaled(self.label_offset[1], sy),
            ];
            self.thumbnail_offset = [
                scaled(self.thumbnail_offset[0], sx),
                scaled(self.thumbnail_offset[1], sy),
            ];
        }
        self.rect = rect;
    }

    /// The frame rectangle the button's own subpicture is drawn over before the content is turned: its own area of
    /// the content box (M6.329), or the box.
    pub fn subpicture_rect(&self) -> Option<Rect> {
        self.subpicture
            .as_ref()
            .map(|sub| sub.rect_in(self.content_box()))
    }

    /// The centre of the content box, which the content turns about.
    pub fn content_centre(&self) -> (f32, f32) {
        let body = self.content_box();
        (
            f32::from(body.x) + f32::from(body.w) * 0.5,
            f32::from(body.y) + f32::from(body.h) * 0.5,
        )
    }

    /// Where the video thumbnail is drawn before the content is turned: its place moved by its offset.
    pub fn thumbnail_placed(&self) -> Option<Rect> {
        let area = self.thumbnail_rect()?;
        let shift = |start: u16, offset: i16| {
            u16::try_from((i32::from(start) + i32::from(offset)).max(0)).unwrap_or(u16::MAX)
        };
        Some(Rect {
            x: shift(area.x, self.thumbnail_offset[0]),
            y: shift(area.y, self.thumbnail_offset[1]),
            ..area
        })
    }

    /// Where the button's text goes: the part of the content box its video thumbnail leaves (below it, else above
    /// it), or the whole box.
    pub fn label_rect(&self) -> Rect {
        let rect = self.content_box();
        let Some(area) = self.thumbnail_rect() else {
            return rect;
        };
        let bottom = rect.y.saturating_add(rect.h);
        let area_bottom = area.y.saturating_add(area.h);
        let below = bottom.saturating_sub(area_bottom);
        let above = area.y.saturating_sub(rect.y);
        // A strip thinner than this cannot hold a readable line.
        const MIN_STRIP: u16 = 8;
        if below >= above && below >= MIN_STRIP {
            Rect {
                y: area_bottom,
                h: below,
                ..rect
            }
        } else if above >= MIN_STRIP {
            Rect { h: above, ..rect }
        } else {
            rect
        }
    }
}

/// Where a button's video thumbnail takes its picture: a video asset and the time of its still picture, which is
/// also where a moving thumbnail starts and loops back to. (M6.1324: kept in a project file as the picture of a button
/// converted to an object, [`crate::ConvertedThumbnail::picture`].)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailSource {
    /// The video.
    pub asset: AssetId,
    /// The still picture: the chapter's poster frame, or the chapter (a time in the file).
    pub start: Tick,
    /// Where the part of the file the timeline plays ends, when it was trimmed (`None`: at its end).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Tick>,
    /// The timeline it is on and the time there (`None` for a slideshow's slide).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_timeline: Option<(TimelineId, Tick)>,
    /// Whether the chapter has a poster frame. Without one, a still thumbnail shows the chapter's first bright
    /// (non-black) frame from `start`, and a moving one plays from `start` (Encore).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub poster: bool,
    /// Whether the asset is a still picture (a slideshow's first slide): the thumbnail shows it as it is, and it
    /// does not move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
}

/// One video thumbnail of a menu: the button, its area in the frame and its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuThumbnail {
    /// The button's index (M6.1324: past the buttons, a converted button's frame, [`Menu::thumbnail_holder`]).
    pub button: usize,
    /// The thumbnail's area in the frame.
    pub rect: Rect,
    /// Where its picture comes from.
    pub source: ThumbnailSource,
    /// M6.1324: the picture kept in the video frame of a button converted to an object: a still picture, as a still
    /// thumbnail shows it, which a menu's Animate Buttons does not play (Encore).
    pub kept: bool,
}

/// How many frames of the disc a video is shown for, when that is known (asked for the clips in front of the one a
/// time falls in).
pub type ClipFrames<'a> = &'a dyn Fn(AssetId) -> Option<i64>;

impl Timeline {
    /// M6.863: what plays at `time` of the timeline: the video, the time in its file and where the file's used part
    /// ends (`None`: at its end). In front of a clip moved away from the one before it, it is that clip's start; past
    /// the end, the last clip. A clip whose length is needed and not known is taken to play at `time`.
    pub fn in_clips(
        &self,
        rate: filmcraft_time::FrameRate,
        time: Tick,
        frames: ClipFrames<'_>,
    ) -> (AssetId, Tick, Option<Tick>) {
        let mut at = 0_i64;
        let videos = self.videos();
        let mut found = (self.video, time, None);
        for (index, video) in videos.iter().copied().enumerate() {
            at = at.saturating_add(i64::from(self.video_gap(index)));
            let trim = self.video_trim(index);
            let start = rate.tick_of(at);
            let inside = time.0.saturating_sub(start.0).max(0);
            found = (
                video,
                Tick(rate.tick_of(i64::from(trim.start)).0.saturating_add(inside)),
                trim.end.map(|end| rate.tick_of(i64::from(end))),
            );
            if index.saturating_add(1) >= videos.len() {
                break;
            }
            let Some(end) = trim.end.map(i64::from).or_else(|| frames(video)) else {
                break;
            };
            at = at.saturating_add(end.saturating_sub(i64::from(trim.start)).max(0));
            if time < rate.tick_of(at) {
                break;
            }
        }
        found
    }
}

impl Project {
    /// M6.893: the video picture the editor shows the pop-up menu `menu` over (its Background Timeline and Frame): the
    /// video that plays there and the time in its file. `frames` as for [`Timeline::in_clips`].
    pub fn popup_picture(&self, menu: &Menu, frames: ClipFrames<'_>) -> Option<(AssetId, Tick)> {
        let background = menu.popup_background.filter(|_| menu.popup)?;
        let timeline = self.timelines.get(&background.timeline)?;
        let rate = self.settings.frame_rate();
        let (video, time, _) = timeline.in_clips(rate, background.time, frames);
        Some((video, time))
    }

    /// What a video thumbnail linked to `link` shows (Encore): a timeline's chapter (its poster frame, or the
    /// chapter) of a video that is online, a slideshow's first slide, or the first entry of a playlist or a chapter
    /// playlist. `None` for other links (and empty lists), which leave the thumbnail's own pixels. `frames` tells how
    /// long the videos of a timeline of several clips are.
    pub fn thumbnail_source(&self, link: &Link, frames: ClipFrames<'_>) -> Option<ThumbnailSource> {
        let (id, chapter) = match link {
            Link::Timeline { id, chapter } => (id, chapter),
            Link::Slideshow { id } => {
                let slide = self.slideshows.get(id)?.slides.first()?;
                let picture = self
                    .assets
                    .get(&slide.asset)
                    .filter(|asset| asset.kind == AssetKind::Image && !asset.offline)?;
                return Some(ThumbnailSource {
                    asset: picture.id,
                    start: Tick::ZERO,
                    end: None,
                    on_timeline: None,
                    poster: true,
                    still: true,
                });
            }
            Link::Playlist { id } => {
                // (M6.1274: an item that plays from a chapter or an entry shows it.)
                let first = self.playlists.get(id)?.items.first()?.link();
                return self.thumbnail_source(&first, frames);
            }
            Link::ChapterPlaylist { id, entry } => {
                let list = self.chapter_playlists.get(id)?;
                // M6.1266: a link to an entry shows the entry's chapter.
                let entry = usize::try_from(entry.unwrap_or(0)).ok()?;
                let first = Link::Timeline {
                    id: list.timeline,
                    chapter: *list.chapters.get(entry)?,
                };
                return self.thumbnail_source(&first, frames);
            }
            _ => return None,
        };
        let timeline = self.timelines.get(id)?;
        let (time, poster) = match usize::try_from(*chapter)
            .ok()
            .and_then(|index| timeline.chapters.get(index))
        {
            Some(found) => (found.poster.unwrap_or(found.time), found.poster.is_some()),
            None if *chapter == 0 => (Tick::ZERO, false),
            None => return None,
        };
        let (video, start, end) = timeline.in_clips(self.settings.frame_rate(), time, frames);
        let video = self
            .assets
            .get(&video)
            .filter(|asset| asset.kind == AssetKind::Video && !asset.offline)?;
        Some(ThumbnailSource {
            asset: video.id,
            start,
            end,
            on_timeline: Some((timeline.id, time)),
            poster,
            still: false,
        })
    }

    /// M6.1282: the shape of the DVD title whose whole frame a video thumbnail of `source` shows, `true` for 16:9 (the
    /// timeline's, the disc's for a slideshow's): Encore CS6 stretches the title's 720-wide frame over the thumbnail's
    /// area, the black bars beside the picture too. `None` on a Blu-ray, whose thumbnails show the picture alone. The
    /// disc and the menu editor (M6.1287) show it so.
    #[must_use]
    pub fn thumbnail_title_wide(&self, source: &ThumbnailSource) -> Option<bool> {
        if self.settings.kind != crate::model::DiscKind::Dvd {
            return None;
        }
        Some(
            source
                .on_timeline
                .and_then(|(timeline, _)| self.timelines.get(&timeline))
                .map_or(self.settings.widescreen, |timeline| {
                    timeline.wide(&self.settings)
                }),
        )
    }

    /// The video thumbnails of `menu` that have a picture: each button with a thumbnail area and a link to a video,
    /// then (M6.1324) each video frame of a button converted to an object, which shows what its button linked to as
    /// Encore's does, numbered on from the buttons ([`Menu::thumbnail_holder`]) (`frames` as for
    /// [`Project::thumbnail_source`]).
    pub fn menu_thumbnails(&self, menu: &Menu, frames: ClipFrames<'_>) -> Vec<MenuThumbnail> {
        let buttons = menu
            .buttons
            .iter()
            .enumerate()
            .filter_map(|(button, found)| {
                Some(MenuThumbnail {
                    button,
                    rect: found.thumbnail_rect()?,
                    source: self.thumbnail_source(&found.link, frames)?,
                    kept: false,
                })
            });
        // (M6.1330: a frame that keeps its pixels is drawn with them, by the menu itself.)
        let kept = menu
            .converted_thumbnails()
            .enumerate()
            .filter_map(|(number, (frame, kept))| {
                let source = kept.picture.filter(|picture| {
                    kept.pixels.is_none() && self.assets.contains_key(&picture.asset)
                })?;
                Some(MenuThumbnail {
                    button: menu.buttons.len().checked_add(number)?,
                    rect: frame.thumbnail_rect()?,
                    source,
                    kept: true,
                })
            });
        buttons.chain(kept).collect()
    }

    /// M6.1330: keeps in the video frame of the PSD button set that `button` of `menu` was converted to (Object ▸
    /// Convert to Object, [`Menu::convert_psd_set`]) the picture the button's frame showed, of what it linked to, as
    /// its pixels at the frame's size (`pixels`), as Encore keeps it ([`crate::ConvertedThumbnail::pixels`]). Nothing
    /// for a frame that keeps a picture already (its set converted before).
    pub fn keep_converted_pixels(
        &mut self,
        menu: crate::MenuId,
        button: &Button,
        pixels: crate::KeptPicture,
    ) {
        let Some(set) = crate::DeletedPsdSet::of(button) else {
            return;
        };
        let frame = self.menu_mut(menu).and_then(|found| {
            found
                .converted_psd_sets
                .iter_mut()
                .find(|converted| converted.set == set)?
                .thumbnail
                .as_mut()
        });
        if let Some(frame) = frame.filter(|frame| frame.picture.is_none() && frame.pixels.is_none())
        {
            frame.pixels = Some(pixels);
        }
    }

    /// M6.1330: the video frames of converted buttons that keep the picture of an asset there is (as an M6.1324 build
    /// kept it, [`crate::ConvertedThumbnail::picture`]) but not its pixels: each one's menu, its place among the
    /// menu's converted sets, the frame as a button that has only it, and the picture.
    pub fn frames_without_pixels(&self) -> Vec<(crate::MenuId, usize, Button, ThumbnailSource)> {
        let mut found = Vec::new();
        for menu in self.menus.values() {
            if menu.background.document().is_none() {
                continue;
            }
            for (index, converted) in menu.converted_psd_sets.iter().enumerate() {
                let Some(kept) = converted.thumbnail.as_ref() else {
                    continue;
                };
                let Some(source) = kept.picture.filter(|source| {
                    kept.pixels.is_none() && self.assets.contains_key(&source.asset)
                }) else {
                    continue;
                };
                if let Some(frame) = menu.converted_thumbnail(converted) {
                    found.push((menu.id, index, frame, source));
                }
            }
        }
        found
    }

    /// M6.1330: keeps `pixels` in the video frame of the converted set `index` of `menu` ([`Project::frames_without_pixels`]),
    /// in place of the picture of an asset it kept.
    pub fn keep_frame_pixels(
        &mut self,
        menu: crate::MenuId,
        index: usize,
        pixels: crate::KeptPicture,
    ) {
        let frame = self
            .menu_mut(menu)
            .and_then(|found| found.converted_psd_sets.get_mut(index)?.thumbnail.as_mut());
        if let Some(frame) = frame {
            frame.pixels = Some(pixels);
            frame.picture = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ThumbnailArea, ThumbnailSource};
    use crate::{Link, Project, Rect, Tick, TimelineId};

    #[test]
    fn an_area_moves_and_scales_with_its_button() {
        let button = Rect {
            x: 100,
            y: 50,
            w: 200,
            h: 100,
        };
        let area = ThumbnailArea::within(
            button,
            Rect {
                x: 110,
                y: 60,
                w: 180,
                h: 60,
            },
        );
        assert_eq!(
            area,
            Some(ThumbnailArea {
                x: 500,
                y: 1000,
                w: 9000,
                h: 6000
            })
        );
        let area = area.unwrap_or(ThumbnailArea::WHOLE);
        assert_eq!(
            area.rect_in(button),
            Rect {
                x: 110,
                y: 60,
                w: 180,
                h: 60
            }
        );
        // Moved and twice as large.
        assert_eq!(
            area.rect_in(Rect {
                x: 0,
                y: 0,
                w: 400,
                h: 200
            }),
            Rect {
                x: 20,
                y: 20,
                w: 360,
                h: 120
            }
        );
        // Outside the button: nothing; fractions out of range stay inside the button.
        assert_eq!(
            ThumbnailArea::within(
                button,
                Rect {
                    x: 400,
                    y: 0,
                    w: 10,
                    h: 10
                }
            ),
            None
        );
        let wild = ThumbnailArea {
            x: u16::MAX,
            y: u16::MAX,
            w: u16::MAX,
            h: u16::MAX,
        };
        let rect = wild.rect_in(button);
        assert!(rect.x < 300 && rect.y < 150 && rect.w >= 1 && rect.h >= 1);
    }

    #[test]
    fn a_thumbnail_shows_the_linked_chapters_poster_frame() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!("disccraft-thumbnail-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let video = dir.join("clip.m2v");
        std::fs::write(&video, b"")?;
        let shown = |project: &Project, link: &Link| project.thumbnail_source(link, &|_| None);
        let mut project = Project::default();
        let asset = project.add_asset(&video)?;
        if let Some(found) = project.assets.get_mut(&asset) {
            found.kind = crate::AssetKind::Video;
        }
        let timeline = project.add_timeline(asset, Some("Movie".to_owned()))?;
        let _ = project.add_chapter(timeline, Tick(1000), None)?;
        let at = |chapter: u32| Link::Timeline {
            id: timeline,
            chapter,
        };
        assert_eq!(
            shown(&project, &at(0)),
            Some(ThumbnailSource {
                asset,
                start: Tick::ZERO,
                end: None,
                on_timeline: Some((timeline, Tick::ZERO)),
                poster: false,
                still: false,
            })
        );
        let second = shown(&project, &at(1)).map(|source| source.start);
        assert_eq!(second, Some(Tick(1000)));
        project.set_poster_frame(timeline, 1, Some(Tick(1200)))?;
        let second = shown(&project, &at(1)).map(|source| (source.start, source.poster));
        // A poster frame is shown as it is (without one, a still thumbnail looks for a bright frame).
        assert_eq!(second, Some((Tick(1200), true)));
        assert_eq!(shown(&project, &at(9)), None);
        assert_eq!(shown(&project, &Link::Stop), None);

        // A slideshow shows its first slide; a playlist and a chapter playlist their first entry (Encore).
        let picture = dir.join("slide.png");
        std::fs::write(&picture, b"")?;
        let slide = project.add_asset(&picture)?;
        if let Some(found) = project.assets.get_mut(&slide) {
            found.kind = crate::AssetKind::Image;
        }
        let show = project.add_slideshow(None)?;
        assert_eq!(shown(&project, &Link::Slideshow { id: show }), None);
        let _ = project.add_slide(show, slide, Tick(5000 * 254_016_000))?;
        let still = shown(&project, &Link::Slideshow { id: show });
        assert_eq!(
            still,
            Some(ThumbnailSource {
                asset: slide,
                start: Tick::ZERO,
                end: None,
                on_timeline: None,
                poster: true,
                still: true,
            })
        );
        let list = project.add_playlist(None)?;
        assert_eq!(shown(&project, &Link::Playlist { id: list }), None);
        let _ = project.add_playlist_entry(list, crate::PlaylistItem::Slideshow(show), None)?;
        let _ = project.add_playlist_item(list, timeline)?;
        assert_eq!(shown(&project, &Link::Playlist { id: list }), still);
        let chapters = project.add_chapter_playlist(timeline, None)?;
        let _ = project.add_chapter_playlist_entry(chapters, 1, None)?;
        let _ = project.add_chapter_playlist_entry(chapters, 0, None)?;
        let first = shown(&project, &Link::chapter_playlist(chapters)).map(|source| source.start);
        assert_eq!(first, Some(Tick(1200)));
        // M6.1266: an entry shows its chapter.
        let entry = |entry| Link::ChapterPlaylist {
            id: chapters,
            entry: Some(entry),
        };
        let second = shown(&project, &entry(1)).map(|source| source.start);
        assert_eq!(second, Some(Tick::ZERO));
        assert_eq!(shown(&project, &entry(2)), None);
        assert_eq!(
            shown(
                &project,
                &Link::Timeline {
                    id: TimelineId(999),
                    chapter: 0
                }
            ),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
    /// M6.1324, Encore CS6 2026-12-18 (docs/encore-behavior.md 9.79, D10): the video frame of a PSD button converted to
    /// an object keeps the picture the button showed, numbered after the buttons' thumbnails, where the button had it
    /// (moved on its own too): a poster frame set afterwards and the timeline taken away do not change it, the video
    /// it shows is in use, and the frame's move scales with the menu's.
    #[test]
    fn a_converted_buttons_frame_keeps_its_picture_after_the_buttons()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::{MenuBackground, ThumbnailArea};
        let dir = std::env::temp_dir().join(format!(
            "disccraft-converted-thumbnail-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let (video, psd) = (dir.join("clip.m2v"), dir.join("menu.psd"));
        std::fs::write(&video, b"")?;
        std::fs::write(&psd, b"")?;
        let mut project = Project::default();
        let asset = project.add_asset(&video)?;
        if let Some(found) = project.assets.get_mut(&asset) {
            found.kind = crate::AssetKind::Video;
        }
        let timeline = project.add_timeline(asset, Some("Movie".to_owned()))?;
        let _ = project.add_chapter(timeline, Tick(1000), None)?;
        let _ = project.add_chapter(timeline, Tick(2000), None)?;
        let document = project.add_asset(&psd)?;
        let menu = project.add_menu(None)?;
        let rect = Rect {
            x: 100,
            y: 100,
            w: 200,
            h: 100,
        };
        let link = Link::Timeline {
            id: timeline,
            chapter: 2,
        };
        let _ = project.add_button(menu, "Chapter".to_owned(), Some(rect), link.clone())?;
        let _ = project.add_button(menu, "Play".to_owned(), None, Link::Stop)?;
        let frames = |_| None;
        let found = project.menu_mut(menu).ok_or("menu")?;
        found.background = MenuBackground::image(document);
        let mut button = found.buttons.remove(0);
        button.psd_layer = Some(5);
        button.thumbnail = Some(ThumbnailArea::WHOLE);
        button.thumbnail_offset = [20, 10];
        found.convert_psd_set(&button);
        // As an M6.1324 build kept it: the picture of what the button linked to.
        let picture = project.thumbnail_source(&button.link, &frames);
        if let Some(kept) = project
            .menu_mut(menu)
            .and_then(|found| found.converted_psd_sets.first_mut())
            .and_then(|converted| converted.thumbnail.as_mut())
        {
            kept.picture = picture;
        }

        let shown = |project: &Project| -> Result<Vec<(usize, Rect, Tick, bool)>, String> {
            let menu = project.menu(menu).ok_or("menu")?;
            Ok(project
                .menu_thumbnails(menu, &frames)
                .into_iter()
                .map(|found| (found.button, found.rect, found.source.start, found.kept))
                .collect())
        };
        assert_eq!(shown(&project)?, [(1, rect, Tick(2000), true)]);
        let holder = project
            .menu(menu)
            .and_then(|found| found.thumbnail_holder(1))
            .ok_or("frame")?;
        assert_eq!(
            holder.thumbnail_placed(),
            Some(Rect {
                x: 120,
                y: 110,
                ..rect
            })
        );
        assert_eq!(holder.link, Link::NotSet);

        // Kept as it was: a poster frame set afterwards and the chapter before it taken away do not change it.
        project.set_poster_frame(timeline, 2, Some(Tick(2500)))?;
        project.remove_chapter(timeline, 1)?;
        assert_eq!(shown(&project)?, [(1, rect, Tick(2000), true)]);

        // Moved into a frame twice as large, its own move twice as far.
        let found = project.menu_mut(menu).ok_or("menu")?;
        crate::hd_frame::move_menu(found, [2.0, 0.0, 2.0, 0.0], (1920, 1080));
        let holder = found.thumbnail_holder(1).ok_or("frame")?;
        assert_eq!(
            holder.thumbnail_placed(),
            Some(Rect {
                x: 240,
                y: 220,
                w: 400,
                h: 200
            })
        );

        // The timeline taken away, the picture stays.
        project.remove_timeline(timeline)?;
        assert_eq!(
            shown(&project)?.first().map(|found| found.2),
            Some(Tick(2000))
        );

        // M6.1330: made its pixels (when the project is opened), it is no thumbnail of the asset any more, which can
        // go, as in Encore; the pixels stay. A frame that keeps a picture takes no other.
        let without = project.frames_without_pixels();
        assert_eq!(without.len(), 1);
        let (found_menu, index, frame, source) = without.first().cloned().ok_or("frame")?;
        assert_eq!((found_menu, index, source.start), (menu, 0, Tick(2000)));
        assert_eq!(
            frame.thumbnail_placed().map(|place| (place.w, place.h)),
            Some((400, 200))
        );
        let pixels = crate::KeptPicture::new(2, 1, &[9; 6]).ok_or("pixels")?;
        project.keep_frame_pixels(menu, index, pixels.clone());
        assert!(project.frames_without_pixels().is_empty());
        assert_eq!(shown(&project)?, []);
        project.keep_converted_pixels(
            menu,
            &button,
            crate::KeptPicture::new(1, 1, &[1; 3]).ok_or("one")?,
        );
        project.remove_asset(asset)?;
        let kept = project
            .menu(menu)
            .and_then(|found| {
                found
                    .converted_thumbnails()
                    .next()
                    .map(|(_, kept)| kept.clone())
            })
            .ok_or("kept")?;
        assert_eq!((kept.pixels, kept.picture), (Some(pixels), None));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
    /// M6.863: on a timeline of several clips, trimmed and moved, a chapter's picture is the one that plays there.
    #[test]
    fn a_thumbnail_shows_the_clip_that_plays_there() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("thumbnail-clips")?;
        let mut project = Project::default();
        let mut videos = Vec::new();
        for name in ["a.m2v", "b.m2v", "c.m2v"] {
            let path = dir.path().join(name);
            std::fs::write(&path, b"")?;
            videos.push(project.add_asset(&path)?);
        }
        let &[a, b, c] = videos.as_slice() else {
            return Err("three videos".into());
        };
        let rate = project.settings.frame_rate();
        let timeline = project.add_timeline(a, None)?;
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        // a: frames 30 to 100 at 0; b: its 50 frames at 80, behind 10 black ones; c from its frame 5 at 130.
        found.more_video = vec![b, c];
        let trim = |start, end| crate::ClipTrim { start, end };
        found.video_trims = vec![trim(30, Some(100)), trim(0, None), trim(5, Some(45))];
        found.video_gaps = vec![0, 10];
        for frame in [69, 75, 80, 129, 130, 140, 400] {
            let _ = project.add_chapter(timeline, rate.tick_of(frame), None)?;
        }
        let frames = |asset: crate::AssetId| (asset == b).then_some(50);
        let shown = |project: &Project, frames: super::ClipFrames<'_>| -> Vec<_> {
            (0..8)
                .filter_map(|chapter| {
                    let link = Link::Timeline {
                        id: timeline,
                        chapter,
                    };
                    let source = project.thumbnail_source(&link, frames)?;
                    Some((
                        source.asset,
                        rate.frame_at(source.start),
                        source.end.map(|end| rate.frame_at(end)),
                    ))
                })
                .collect()
        };
        assert_eq!(
            shown(&project, &frames),
            [
                (a, 30, Some(100)),
                (a, 99, Some(100)),
                (b, 0, None),
                (b, 0, None),
                (b, 49, None),
                (c, 5, Some(45)),
                (c, 15, Some(45)),
                (c, 275, Some(45)),
            ]
        );
        // M6.893: so is the one a pop-up menu is shown over in the editor (it took the first clip's, at the
        // timeline's time).
        let menu = project.add_menu(None)?;
        for (frame, shown) in [(69, (a, 99)), (85, (b, 5)), (140, (c, 15))] {
            let popup = project.menu_mut(menu).ok_or("no menu")?;
            popup.popup_background = Some(crate::PopupBackground {
                timeline,
                time: rate.tick_of(frame),
            });
            popup.popup = true;
            let popup = project.menu(menu).ok_or("no menu")?;
            let (video, time) = project.popup_picture(popup, &frames).ok_or("no picture")?;
            assert_eq!((video, rate.frame_at(time)), shown);
        }
        // The second clip's length not known: what is past it is taken to be in it.
        assert_eq!(shown(&project, &|_| None).get(5), Some(&(b, 50, None)));
        Ok(())
    }
}
