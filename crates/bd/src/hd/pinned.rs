//! M6.1564: what a Blu-ray title's HD encode makes, pinned beside [`super::ENCODE_VERSION`]: the cache keeps an encode
//! under a key of its source, its format and rates and that version ([`super::cached_paths`]), and a build takes it
//! from there while the program would make the same. When the encoder makes another stream of the same source and
//! settings, the version must be raised (or the key of the sources made otherwise told apart, as `cached_paths` does),
//! or a build goes on taking what the program made before. The test fails when it is not.

use std::error::Error;
use std::path::Path;

use disccraft_project::{BdCodec, BdVideo};
use disccraft_test_support::TempDir;
use disccraft_test_support::pins::{encoders_pinned_here, fnv1a, movie};
use disccraft_transcode::hd::HdPart;

/// The access units of the encode: half a second of 29.97 frames a second at 23.976.
const UNITS: usize = 12;

/// What the encode of `source` for a 1080p title in H.264 into `dir` as `name` makes, as a build encodes a clip
/// ([`super::encoded`]): the hashes of its stream and of its index, and its access units.
fn encoded(source: &Path, dir: &Path, name: &str) -> Result<(u64, u64, usize), Box<dyn Error>> {
    let options =
        super::options(BdCodec::H264, BdVideo::Hd1080p23, (20_000, 40_000)).ok_or("options")?;
    let (es, index) = (
        dir.join(format!("{name}.h264")),
        dir.join(format!("{name}.idx")),
    );
    let units = super::encoded(
        source,
        (&es, &index, None),
        (&options, &HdPart::default()),
        &mut |_| (),
    )?;
    Ok((
        fnv1a(&std::fs::read(&es)?),
        fnv1a(&std::fs::read(&index)?),
        units.len(),
    ))
}

/// M6.1564: half a second of a 640 x 360 movie (written by hand: [`movie`]) encoded for a 1080p title of a Blu-ray in
/// H.264, as a build encodes it (scaled, at 23.976 frames a second, coded by the processor's H.264 encoder, the
/// graphics card's not asked): the movie's hash, the hashes of the stream and its index, and its access units, pinned
/// beside the version. Raising the version alone fails too, until the numbers are pinned again. Elsewhere than where
/// they were pinned ([`encoders_pinned_here`]), the encode is whole and the same when made again.
#[test]
fn what_a_titles_hd_encode_makes_is_pinned_beside_the_version() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("hd-encode-pinned")?;
    let path = dir.join("movie.avi");
    let source = movie(&path, 15, (640, 360))?;
    let (stream, index, units) = encoded(&path, &dir, "first")?;
    assert_eq!(units, UNITS, "half a second at 23.976");
    if !encoders_pinned_here() {
        let again = encoded(&path, &dir, "again")?;
        assert_eq!(again, (stream, index, units), "the same encode made again");
        return Ok(());
    }
    let found = (source, stream, index, units);
    let pinned = (
        0xbe1c_33fe_d7cb_7917,
        0xf797_c17f_dd97_5567,
        0x8489_9360_1fea_27b3,
        UNITS,
    );
    assert_eq!(
        (super::ENCODE_VERSION, found),
        (2, pinned),
        "a Blu-ray title's HD encode makes another stream of the same movie: the encodes kept in a cache are not what \
         the program makes now. Raise ENCODE_VERSION in crates/bd/src/hd.rs (or, when only some sources are encoded \
         otherwise, tell their keys apart in cached_paths there, as the others are), and pin with it in \
         crates/bd/src/hd/pinned.rs (on Windows on x86-64 with AVX2 and FMA): ({:#018x}, {:#018x}, {:#018x}, {}). When \
         the first number (the movie's hash) is another, the movie is written otherwise: pin the numbers alone.",
        found.0,
        found.1,
        found.2,
        found.3
    );
    Ok(())
}
