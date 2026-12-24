//! Times an HD Blu-ray transcode (1080p 23.976 H.264 at 15 Mbit/s) of a file, on the hardware encoder or the CPU:
//! `cargo run --release -p disccraft-platform --example hd_build_time -- <input> <out dir> hw|cpu [vbr|vbr2] [kbps]`.
//! With `DISCCRAFT_GPU_CONVERSION=1` it
//! converts on the graphics card (M12.52), with `DISCCRAFT_MAX_QUALITY=1` it scales with "Use Maximum Render Quality".
//! M12.69: `DISCCRAFT_FORMAT=<width>x<height>@<num>/<den>[i][w]` makes another format (`1280x720@60000/1001`, `i` for
//! interlaced, `w` for an SD frame shown 16:9).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(input), Some(out), Some(engine)) = (args.get(1), args.get(2), args.get(3)) else {
        println!("usage: hd_build_time <input> <out dir> hw|cpu [vbr|vbr2] [kbps]");
        return Ok(());
    };
    disccraft_platform::use_for_transcodes(engine == "hw");
    // M12.52: `DISCCRAFT_GPU_CONVERSION=1` converts the pictures the planes do not take on the graphics card.
    disccraft_platform::use_gpu_conversion(
        std::env::var_os("DISCCRAFT_GPU_CONVERSION").is_some_and(|v| v == "1"),
    );
    let mode = if args.get(4).is_some_and(|mode| mode == "vbr2") {
        disccraft_transcode::RateMode::Vbr2Pass
    } else {
        disccraft_transcode::RateMode::Vbr
    };
    let format = std::env::var("DISCCRAFT_FORMAT").ok().and_then(|format| {
        let (size, rate) = format.split_once('@')?;
        let (width, height) = size.split_once('x')?;
        let flags = rate.trim_start_matches(|c: char| c.is_ascii_digit() || c == '/');
        let (num, den) = rate.trim_end_matches(['i', 'w']).split_once('/')?;
        Some((
            width.parse().ok()?,
            height.parse().ok()?,
            num.parse().ok()?,
            den.parse().ok()?,
            (flags.contains('i'), flags.contains('w')),
        ))
    });
    let (width, height, fps_num, fps_den, (interlaced, wide)) =
        format.unwrap_or((1920, 1080, 24000, 1001, (false, false)));
    let options = disccraft_transcode::hd::HdOptions {
        width,
        height,
        fps_num,
        fps_den,
        target_kbps: args
            .get(5)
            .and_then(|kbps| kbps.parse().ok())
            .unwrap_or(15_000),
        max_kbps: 40_000,
        codec: disccraft_transcode::hd::HdCodec::H264,
        quality: disccraft_transcode::BEST_QUALITY,
        rendering: disccraft_transcode::Rendering {
            max_quality: std::env::var_os("DISCCRAFT_MAX_QUALITY").is_some_and(|v| v == "1"),
            ..disccraft_transcode::Rendering::default()
        },
        mode,
        interlaced,
        wide,
        preset: Default::default(),
    };
    std::fs::create_dir_all(out)?;
    let es = Path::new(out).join("out.h264");
    let index = Path::new(out).join("out.idx");
    let started = std::time::Instant::now();
    let frames = disccraft_transcode::hd::transcode_h264(
        Path::new(input),
        &es,
        &index,
        &options,
        &mut |_| {},
    )?;
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "{engine} {:?}: {frames} frames in {elapsed:.2} s = {:.1} fps, {} bytes{}",
        mode,
        frames as f64 / elapsed,
        std::fs::metadata(&es)?.len(),
        if disccraft_platform::gpu_transcodes() > 0 {
            " (on the card)"
        } else {
            ""
        }
    );
    Ok(())
}
