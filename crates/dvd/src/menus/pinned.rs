//! M6.1564: what a motion menu's play is made of, pinned beside [`super::MOTION_CACHE_VERSION`]: the cache keeps a play
//! under a key of the project, its files and that version (M6.1672: a key that points to the play by what it is made
//! of), and a build (and the preview) takes it from there while the program would make the same. When the program draws
//! or codes another play of the same menu, the version must be raised, or a build goes on taking what the program made
//! before. The test fails when it is not.

use std::error::Error;
use std::path::Path;

use disccraft_project::{Link, MenuBackground, MenuId, Project};
use disccraft_test_support::TempDir;
use disccraft_test_support::pins::{encoders_pinned_here, fnv1a, movie};

/// The pictures of the play: a second at 29.97 frames a second.
const PICTURES: usize = 30;

/// A DVD's menu of a second over the movie at `path` (written by hand: [`movie`]), with a button that plays it.
fn project(path: &Path) -> Result<(Project, MenuId), Box<dyn Error>> {
    let mut project = Project::default();
    let asset = project.add_asset(path)?;
    let title = project.add_timeline(asset, Some("Movie".to_owned()))?;
    let menu = project.add_menu(Some("Moving".to_owned()))?;
    let play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    project.add_button(menu, "Play".to_owned(), None, play)?;
    let found = project.menu_mut(menu).ok_or("menu")?;
    found.background = MenuBackground::Video {
        asset,
        seconds: 1,
        layers: None,
    };
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    Ok((project, menu))
}

/// What the play of `menu` of `project` made into `cache` is: the hashes of its first picture drawn and of its video,
/// and the video's pictures.
fn made(
    project: &Project,
    menu: MenuId,
    cache: &Path,
) -> Result<(u64, u64, usize), Box<dyn Error>> {
    let menu = project.menu(menu).ok_or("menu")?;
    let play = super::encode_motion_menu(project, menu, cache)?;
    let video = play.video.bytes(0..play.video.len())?;
    let parsed = disccraft_psmux::es::parse_video(&video, 0)?;
    Ok((fnv1a(&play.first.rgb), fnv1a(&video), parsed.pictures.len()))
}

/// M6.1564: a DVD's motion menu of a second over a 640 x 360 movie, with a button, made as a build makes it (the movie
/// scaled, the button drawn on it, coded by DiscCraft's MPEG-2 encoder): the movie's hash, the hashes of the first
/// picture drawn and of the video, and its pictures, pinned beside the version. Raising the version alone fails too,
/// until the numbers are pinned again. Elsewhere than where they were pinned ([`encoders_pinned_here`]), the play is
/// whole and the same when made again.
#[test]
fn what_a_motion_menu_makes_is_pinned_beside_the_version() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("motion-menu-pinned")?;
    let path = dir.join("movie.avi");
    let source = movie(&path, 30, (640, 360))?;
    let (project, menu) = project(&path)?;
    let (drawn, video, pictures) = made(&project, menu, &dir.join("first"))?;
    assert_eq!(pictures, PICTURES, "a second of the menu");
    if !encoders_pinned_here() {
        let again = made(&project, menu, &dir.join("again"))?;
        assert_eq!(again, (drawn, video, pictures), "the same play made again");
        return Ok(());
    }
    let found = (source, drawn, video, pictures);
    let pinned = (
        0x199d_5e54_b593_f198,
        0xf159_cdf5_00a5_9d14,
        0x5f31_a8ce_ac9a_e018,
        PICTURES,
    );
    assert_eq!(
        (super::MOTION_CACHE_VERSION, found),
        (1, pinned),
        "a motion menu's play is another of the same menu: the plays kept in a cache are not what the program makes \
         now. Raise MOTION_CACHE_VERSION in crates/dvd/src/menus.rs (also when only the picture drawn is another: a \
         build takes the play the project's key points to without drawing it), and pin with it in \
         crates/dvd/src/menus/pinned.rs (on Windows on x86-64 with AVX2 and FMA): ({:#018x}, {:#018x}, {:#018x}, {}). \
         When the first number (the movie's hash) is another, the movie is written otherwise: pin the numbers alone.",
        found.0,
        found.1,
        found.2,
        found.3
    );
    Ok(())
}
