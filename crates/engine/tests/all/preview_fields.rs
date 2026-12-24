//! The Project Preview shows a title's fields in the order its encode makes them ([`kept_fields`]). Fields made of the
//! pictures of a source of another rate come the bottom one first on a DVD (M6.1319) and on an NTSC SD Blu-ray
//! (M6.1316), as Encore makes them, and the top one first on an HD Blu-ray and (M6.1321) in a title an SD Blu-ray keeps
//! HD. Interlaced video at the disc's rate keeps its own order. The preview had shown made fields the top one first
//! everywhere. M6.1332: an asset's own field order is that of the fields its title's format makes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_engine::kept_fields;
use disccraft_project::{
    BdVideo, BlurayTranscode, DiscKind, FieldOrder, Project, TranscodeMode, VideoStandard,
};
use disccraft_test_support::TempDir;

/// An NTSC disc's frames a second.
const NTSC: (u32, u32) = (30_000, 1001);

/// A second of ffmpeg's test pattern, `size` at `rate`, written to `name` in `dir` with the encoder options `codec`.
fn made(
    ffmpeg: &Path,
    dir: &Path,
    name: &str,
    (size, rate): (&str, &str),
    codec: &[&str],
) -> PathBuf {
    let path = dir.join(name);
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate}"))
        .args(["-t", "1"])
        .args(codec)
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg made {name}");
    path
}

/// The order the preview shows the fields of `file`'s video in (`true` the top one first), the title's video, on a disc
/// of `kind` in `standard` (a Blu-ray's titles `bd_video`), interlaced at `rate`.
fn shown(
    file: &Path,
    (kind, standard, bd_video): (DiscKind, VideoStandard, BdVideo),
    rate: (u32, u32),
) -> Option<bool> {
    let mut project = Project::default();
    let asset = project.add_asset(file).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.settings.kind = kind;
    project.settings.standard = standard;
    project.settings.bd_video = bd_video;
    kept_fields(&project, project.timeline(timeline).unwrap(), asset, rate)
}

#[test]
fn the_preview_shows_fields_in_the_encodes_order() {
    let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("engine-preview-fields").unwrap();
    let h264 = [
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
    ];
    let p25 = made(&ffmpeg, dir.path(), "p25.mp4", ("320x240", "25"), &h264);
    let p59 = made(
        &ffmpeg,
        dir.path(),
        "p59.mp4",
        ("640x360", "60000/1001"),
        &h264,
    );
    let hd59 = made(
        &ffmpeg,
        dir.path(),
        "hd59.mp4",
        ("1920x1080", "60000/1001"),
        &h264,
    );
    let i29 = made(
        &ffmpeg,
        dir.path(),
        "i29.m2v",
        ("720x480", "30000/1001"),
        &[
            "-c:v",
            "mpeg2video",
            "-flags",
            "+ilme+ildct",
            "-vf",
            "setfield=tff",
        ],
    );
    let dvd = (DiscKind::Dvd, VideoStandard::Ntsc, BdVideo::Sd);
    let sd_blu_ray = (DiscKind::BluRay, VideoStandard::Ntsc, BdVideo::Sd);
    let hd_blu_ray = (DiscKind::BluRay, VideoStandard::Ntsc, BdVideo::Hd1080i59);

    // A progressive source of another rate: its pictures' fields the bottom one first on a DVD and an NTSC SD Blu-ray,
    // the top one first in 1080i.
    assert_eq!(shown(&p25, dvd, NTSC), Some(false), "25p on a DVD");
    assert_eq!(shown(&p59, dvd, NTSC), Some(false), "59.94p on a DVD");
    assert_eq!(
        shown(&p25, sd_blu_ray, NTSC),
        Some(false),
        "25p on an SD Blu-ray"
    );
    assert_eq!(
        shown(&p59, sd_blu_ray, NTSC),
        Some(false),
        "59.94p on an SD Blu-ray"
    );
    assert_eq!(shown(&p25, hd_blu_ray, NTSC), Some(true), "25p in 1080i");
    // M6.1321: an SD Blu-ray keeps 1080p59.94 HD as 1080i59.94, made the top field first as on an HD Blu-ray; a DVD
    // makes it SD, the bottom field first.
    let mut project = Project::default();
    let asset = project.add_asset(&hd59).unwrap();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Sd;
    assert_eq!(
        disccraft_dvd::asset_bd_video(&project, asset),
        BdVideo::Hd1080i59
    );
    assert_eq!(
        shown(&hd59, sd_blu_ray, NTSC),
        Some(true),
        "1080p59.94 kept HD on an SD Blu-ray"
    );
    assert_eq!(shown(&hd59, dvd, NTSC), Some(false), "1080p59.94 on a DVD");
    // Interlaced video at the disc's rate keeps its own order.
    assert_eq!(
        shown(&i29, dvd, NTSC),
        Some(true),
        "29.97i top first on a DVD"
    );
    assert_eq!(
        shown(&i29, sd_blu_ray, NTSC),
        Some(true),
        "29.97i top first on an SD Blu-ray"
    );
    // Progressive video at the disc's rate is shown a frame at a time.
    assert_eq!(
        shown(
            &p25,
            (DiscKind::Dvd, VideoStandard::Pal, BdVideo::Sd),
            (25, 1)
        ),
        None,
        "25p on a PAL DVD"
    );

    // M6.1332: an asset's own field order is that of the fields its title's format makes: Lower on the 1080p59.94 an SD
    // Blu-ray keeps HD (made the top one first), Upper on the 25p of a DVD (the bottom one first); None (Progressive) a
    // frame at a time. Interlaced video at the disc's rate keeps its fields' own order (the fields are turned round).
    assert_eq!(
        shown_in(&hd59, sd_blu_ray, FieldOrder::Lower),
        Some(false),
        "1080p59.94 kept HD on an SD Blu-ray, Lower"
    );
    assert_eq!(
        shown_in(&p25, dvd, FieldOrder::Upper),
        Some(true),
        "25p on a DVD, Upper"
    );
    assert_eq!(
        shown_in(&p25, dvd, FieldOrder::Progressive),
        None,
        "25p on a DVD, None"
    );
    assert_eq!(
        shown_in(&i29, dvd, FieldOrder::Lower),
        Some(true),
        "29.97i top first on a DVD, Lower"
    );
}

/// M6.1332: [`shown`] at the NTSC rate with the asset's own field order `order` (its DVD and its Blu-ray transcode).
fn shown_in(
    file: &Path,
    (kind, standard, bd_video): (DiscKind, VideoStandard, BdVideo),
    order: FieldOrder,
) -> Option<bool> {
    let mut project = Project::default();
    let asset = project.add_asset(file).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.settings.kind = kind;
    project.settings.standard = standard;
    project.settings.bd_video = bd_video;
    let own = project.assets.get_mut(&asset).unwrap();
    own.transcode_kbps = Some(6000);
    own.transcode_field_order = Some(order);
    own.bluray_transcode = Some(BlurayTranscode {
        kbps: 18_000,
        max_kbps: 30_000,
        preset: String::new(),
        quality: 5,
        mode: TranscodeMode::Vbr,
    });
    own.bluray_field_order = Some(order);
    kept_fields(&project, project.timeline(timeline).unwrap(), asset, NTSC)
}
