//! Converts a file to DVD MPEG-2 (720 wide, NTSC, 6 Mbit/s or `DISCCRAFT_KBPS`) and prints how long it took, for timing the DVD
//! transcode (M12.24, M6.365).
//!
//! `cargo run --release -p disccraft-transcode --example dvd_time -- <input> <out.m2v> <out.wav>`

use std::error::Error;
use std::path::Path;

use disccraft_transcode::{TranscodeOptions, transcode};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(input), Some(video), Some(audio)) = (args.get(1), args.get(2), args.get(3)) else {
        return Err("usage: dvd_time <input> <out.m2v> <out.wav>".into());
    };
    // `DISCCRAFT_MAX_QUALITY=1` is "Use Maximum Render Quality" (M12.52's measurements; the graphics card's conversion
    // is the platform crate's: `disccraft-cli` with `DISCCRAFT_GPU_CONVERSION=1`).
    let on = |name: &str| std::env::var_os(name).is_some_and(|v| v == "1");
    // M6.756: `DISCCRAFT_KBPS` another rate, `DISCCRAFT_SCAN_FILE` where one-pass VBR keeps its scan (timing a
    // transcode at another rate that reads it).
    let kbps = std::env::var("DISCCRAFT_KBPS")
        .ok()
        .and_then(|kbps| kbps.parse::<u32>().ok())
        .unwrap_or(6_000);
    let options = TranscodeOptions {
        video_bitrate: kbps.saturating_mul(1000),
        max_bitrate: 9_000_000,
        rendering: disccraft_transcode::Rendering {
            max_quality: on("DISCCRAFT_MAX_QUALITY"),
            ..disccraft_transcode::Rendering::default()
        },
        scan_file: std::env::var_os("DISCCRAFT_SCAN_FILE").map(std::path::PathBuf::from),
        ..TranscodeOptions::default()
    };
    let started = std::time::Instant::now();
    let output = transcode(
        Path::new(input),
        Path::new(video),
        Path::new(audio),
        &options,
        &mut |_| {},
    )?;
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "{} frames in {seconds:.2} s ({:.0} fps)",
        output.frames,
        output.frames as f64 / seconds
    );
    Ok(())
}
