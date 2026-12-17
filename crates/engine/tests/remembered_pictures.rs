//! M6.1228: the Timeline viewer's pictures that an earlier run remembered (M6.486) of an MPEG-2 video elementary stream
//! (`.m2v`) are made again: before M6.1224, from an I picture without a sequence header to the next GOP, the picture
//! was the next GOP's. Those of other files are used as before.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use disccraft_engine::{PlayerFrame, remember_timeline_picture, remembered_timeline_picture};
use disccraft_test_support::TempDir;

/// The name a picture at 1.5 seconds (until 3), of 128 by 72 pixels at most, was remembered under before M6.1228.
const OLD_NAME: &str = "tlpic128x72a1500b3000";

#[test]
fn pictures_of_an_m2v_remembered_before_m6_1224_are_made_again() {
    let dir = TempDir::new("remembered-pictures").unwrap();
    disccraft_engine::enable_media_cache(&dir.path().join("cache"));
    let frame = PlayerFrame {
        seconds: 1.5,
        width: 4,
        height: 2,
        rgb: (0..24).collect(),
    };
    // As M6.486 keeps a picture: its width and height (little-endian), then its pixels.
    let old = [&4u32.to_le_bytes()[..], &2u32.to_le_bytes(), &[9; 24]].concat();
    // An MPEG-2 and an MPEG-1 video elementary stream (their sequence header), a program stream (its pack header).
    let files: [(&str, &[u8], bool); 3] = [
        ("a.m2v", &[0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24], false),
        ("b.m1v", &[0, 0, 1, 0xB3, 0x16, 0x00, 0xF0, 0x15], false),
        ("c.mpg", &[0, 0, 1, 0xBA, 0x44, 0x00, 0x04, 0x00], true),
    ];
    for (name, head, kept) in files {
        let path = dir.path().join(name);
        std::fs::write(&path, head).unwrap();
        disccraft_transcode::store_blob(OLD_NAME, &path, &old);
        assert_eq!(
            disccraft_transcode::cached_blob(OLD_NAME, &path),
            Some(old.clone())
        );
        let found = remembered_timeline_picture(&path, 1.5, 3.0, (128, 72));
        assert_eq!(found.is_some(), kept, "{name}: {found:?}");
        // Remembered again, it is the new one.
        remember_timeline_picture(&path, (1.5, 3.0), (128, 72), &frame);
        let found = remembered_timeline_picture(&path, 1.5, 3.0, (128, 72));
        assert_eq!(found.as_ref(), Some(&frame), "{name}");
    }
}
