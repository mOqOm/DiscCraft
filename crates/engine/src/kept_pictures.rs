//! M6.1330: the pictures the video frames of buttons converted to objects keep as their pixels
//! ([`disccraft_project::ConvertedThumbnail::pixels`]), as Encore's object keeps the picture its frame showed: a poster
//! frame set afterwards, the menu's Animate Buttons and the timeline or the asset taken away do not change it
//! (docs/encore-behavior.md 9.79).

use disccraft_project::{
    Button, ConvertedPsdSet, DeletedPsdSet, KeptPicture, MAX_KEPT_HEIGHT, MAX_KEPT_WIDTH, MenuId,
    Project,
};

/// Keeps in the video frame of the set `button` of menu `menu` was converted to (Object ▸ Convert to Object) the
/// picture the button's frame showed, of what it linked to, as its pixels. Nothing when the button had no frame or
/// linked to no picture that can be read (the frame shows its own pixels).
pub(crate) fn keep_converted(project: &mut Project, menu: MenuId, button: &Button) {
    let rate = project.settings.frame_rate().as_f64();
    let frames = |video| {
        let probe = disccraft_transcode::probe_video(&project.assets.get(&video)?.media_file());
        // `as` saturates; a clip's length is far inside the range.
        Some((probe.ok()?.seconds * rate).round() as i64)
    };
    let Some(source) = project.thumbnail_source(&button.link, &frames) else {
        return;
    };
    let set = DeletedPsdSet::of(button);
    let frame = project.menu(menu).and_then(|found| {
        let converted: &ConvertedPsdSet = found
            .converted_psd_sets
            .iter()
            .find(|converted| Some(&converted.set) == set.as_ref())?;
        found.converted_thumbnail(converted)
    });
    let Some(pixels) = frame.and_then(|frame| frame_pixels(project, &source, &frame)) else {
        return;
    };
    project.keep_converted_pixels(menu, button, pixels);
}

/// Makes the pixels of the pictures that the frames of a project saved by an M6.1324 build keep as the picture of an
/// asset ([`disccraft_project::ConvertedThumbnail::picture`]), so that the asset can go, as in Encore. A picture that
/// cannot be read stays as it was.
pub(crate) fn make_pixels(project: &mut Project) {
    for (menu, index, frame, source) in project.frames_without_pixels() {
        if let Some(pixels) = frame_pixels(project, &source, &frame) {
            project.keep_frame_pixels(menu, index, pixels);
        }
    }
}

/// The picture of `source` for the video frame `frame` (a button that has only it): at the frame's size, as the menu
/// draws it, at most a kept picture's size.
fn frame_pixels(
    project: &Project,
    source: &disccraft_project::ThumbnailSource,
    frame: &Button,
) -> Option<KeptPicture> {
    let area = frame.thumbnail_placed()?;
    let size = (
        area.w.clamp(1, MAX_KEPT_WIDTH),
        area.h.clamp(1, MAX_KEPT_HEIGHT),
    );
    let picture = disccraft_dvd::source_picture(project, source, size)?;
    let rgb = disccraft_menu::fitted_thumbnail(&picture.picture(), size)?;
    KeptPicture::new(size.0, size.1, &rgb)
}
