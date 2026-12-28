//! M6.1618: on a Windows without Media Foundation (an N edition without its Media Feature Pack) the hardware encoder
//! opens NVIDIA's own interface for an interlaced format's fields only, and the graphics card's own path makes the
//! sources it decodes: the videos that the processor encodes then are not made one at a time, as those of the hardware
//! are ([`fills_the_computer`]). A refusing encoder and a graphics card that is never asked stand for the hardware;
//! ffmpeg makes the sources (skipped without it). A file of its own: the hardware is registered for the process.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::RateMode;
use disccraft_transcode::hd::{
    GpuSource, GpuVideo, HardwareConfig, HardwareVideo, HdCodec, HdOptions, HdPart,
    fills_the_computer, set_gpu_transcoder, set_hardware_encoder, set_hardware_frames,
};

fn refusing(_config: &HardwareConfig) -> Result<Box<dyn HardwareVideo>, String> {
    Err("no hardware encoder".to_string())
}

fn no_card(_source: &GpuSource, _config: &HardwareConfig) -> Result<Box<dyn GpuVideo>, String> {
    Err("no graphics card".to_string())
}

#[test]
fn the_processors_videos_are_not_made_alone_without_frames_on_the_hardware() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("hd-hardware-frames").unwrap();
    // A second of MPEG-2 in a program stream (the graphics card does not decode it) and of H.264 in MP4 (it does).
    let mpeg2 = dir.join("source.mpg");
    let h264 = dir.join("source.mp4");
    for (out, codec) in [(&mpeg2, "mpeg2video"), (&h264, "libx264")] {
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=1280x720:rate=24000/1001")
            .args(["-t", "1", "-c:v", codec, "-pix_fmt", "yuv420p"])
            .arg(out)
            .status()
            .unwrap();
        assert!(made.success(), "{codec}");
    }
    let progressive = HdOptions {
        width: 1280,
        height: 720,
        fps_num: 24_000,
        fps_den: 1001,
        target_kbps: 6000,
        max_kbps: 15_000,
        codec: HdCodec::H264,
        quality: 5,
        rendering: disccraft_transcode::Rendering::default(),
        mode: RateMode::Vbr,
        interlaced: false,
        wide: true,
        preset: Default::default(),
    };
    let interlaced = HdOptions {
        width: 1920,
        height: 1080,
        fps_num: 30_000,
        fps_den: 1001,
        interlaced: true,
        ..progressive.clone()
    };
    let mpeg2_out = HdOptions {
        codec: HdCodec::Mpeg2,
        ..progressive.clone()
    };
    let part = HdPart::default();
    let alone =
        |input: &std::path::Path, options: &HdOptions| fills_the_computer(input, options, &part);

    // On the processor, a second is not encoded in stretches: it is made beside others.
    assert!(!alone(&mpeg2, &progressive) && !alone(&h264, &progressive));
    // A hardware encoder of frames makes each H.264 by itself (as before), never MPEG-2.
    set_hardware_encoder(Some(refusing));
    assert!(alone(&mpeg2, &progressive) && alone(&h264, &progressive));
    assert!(!alone(&mpeg2, &mpeg2_out));

    // Without frames on the hardware: only fields go to the encoder, and without the graphics card's own path every
    // progressive video stays on the processor.
    set_hardware_frames(false);
    assert!(
        !alone(&mpeg2, &progressive),
        "the processor's video made alone"
    );
    assert!(!alone(&h264, &progressive));
    assert!(alone(&mpeg2, &interlaced) && alone(&h264, &interlaced));
    assert!(!alone(&mpeg2, &mpeg2_out));
    // The graphics card's own path takes the H.264 it decodes, not the MPEG-2.
    set_gpu_transcoder(Some(no_card));
    assert!(alone(&h264, &progressive));
    assert!(!alone(&mpeg2, &progressive));

    set_gpu_transcoder(None);
    set_hardware_frames(true);
    set_hardware_encoder(None);
}
