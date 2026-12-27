//! M6.1564: what a DVD title's conversion makes, pinned beside [`super::CACHE_VERSION`]: the cache keeps a conversion
//! under a key of its source and settings and that version, and a build takes it from there while the program would
//! make the same. When the conversion makes something else of the same source and settings, the version must be raised
//! (or the key of the sources made otherwise told apart, as `cache_seed` does), or a build goes on taking what the
//! program made before. The test fails when it is not.

use std::error::Error;
use std::path::Path;

use disccraft_project::Project;
use disccraft_test_support::TempDir;
use disccraft_test_support::pins::{encoders_pinned_here, fnv1a, movie};

use super::{Budget, LPCM_STEREO_BITRATE, title_options, transcode_to_cache};

/// The pictures of the movie converted: a second at 29.97 frames a second.
const PICTURES: usize = 30;

/// What the conversion of `source` (a title of `project`) into `cache` under `key` makes: its video's FNV-1a, and its
/// pictures (720 x 480, as a DVD's).
fn converted(
    project: &Project,
    source: &Path,
    (cache, key): (&Path, &str),
) -> Result<(u64, usize), Box<dyn Error>> {
    let budget = Budget {
        video_bitrate: 6_000_000,
        max_bitrate: 9_800_000,
        max_average: 9_800_000,
        wide: true,
        audio_bitrate: LPCM_STEREO_BITRATE,
        mended: false,
    };
    let options = title_options(project, source, &budget, (true, Vec::new()));
    transcode_to_cache("movie", source, cache, key, &options, &mut |_, _| ())?;
    let video = std::fs::read(crate::cache::file(cache, &format!("{key}.m2v")))?;
    let parsed = disccraft_psmux::es::parse_video(&video, 0)?;
    let size = (parsed.sequence.width, parsed.sequence.height);
    assert_eq!(size, (720, 480), "a DVD's picture");
    Ok((fnv1a(&video), parsed.pictures.len()))
}

/// M6.1564: a second of a 640 x 360 movie (written by hand: [`movie`]) converted for a 16:9 title of an NTSC DVD, as a
/// build converts it (scaled, its fields made, coded by DiscCraft's MPEG-2 encoder): the movie's hash, and the video's
/// hash and pictures, pinned beside the version. Raising the version alone fails too, until the numbers are pinned
/// again. Elsewhere than where they were pinned ([`encoders_pinned_here`]), the video is whole and the same when made
/// again.
#[test]
fn what_a_titles_conversion_makes_is_pinned_beside_the_version() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("dvd-conversion-pinned")?;
    let path = dir.join("movie.avi");
    let source = movie(&path, 30, (640, 360))?;
    let mut project = Project::default();
    let asset = project.add_asset(&path)?;
    let _ = project.add_timeline(asset, None)?;
    let cache = dir.join("cache");
    let (video, pictures) = converted(&project, &path, (&cache, "first"))?;
    assert_eq!(pictures, PICTURES, "the movie's frames");
    if !encoders_pinned_here() {
        let again = converted(&project, &path, (&cache, "again"))?;
        assert_eq!(again, (video, pictures), "the same video made again");
        return Ok(());
    }
    let found = (source, video, pictures);
    let pinned = (0x199d_5e54_b593_f198, 0xd065_5684_ac8b_bf4c, PICTURES);
    assert_eq!(
        (super::CACHE_VERSION, found),
        ("disccraft-mpeg2venc-2", pinned),
        "a DVD title's conversion makes another video of the same movie: the conversions kept in a cache are not \
         what the program makes now. Raise CACHE_VERSION in crates/dvd/src/prepare.rs (or, when only some sources are \
         converted otherwise, tell their keys apart in cache_seed there, as the others are), and pin with it in \
         crates/dvd/src/prepare/pinned.rs (on Windows on x86-64 with AVX2 and FMA): ({:#018x}, {:#018x}, {}). When \
         only the first number (the movie's hash) is another, the movie is written otherwise: pin the numbers alone.",
        found.0,
        found.1,
        found.2
    );
    Ok(())
}
