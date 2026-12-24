//! M6.1370: the length of a video asked again, once it is known, does not open the file. The estimate of a project asks
//! the length of each clip's file several times (the title's end, the sound after the video, each clip's share of the
//! disc), and each time read the head of the file to find whether its sound can be had, which the length does not need:
//! a project of 2,000 clips took one and a half times as long to estimate as in 0.1.0-alpha.30, most of it opening
//! files.
//!
//! M6.1376: nor do the other questions the project check asks of each clip's file: which channels its sound is converted
//! to, what kind of file it is, and whether its sound can be had. The check of a project of 2,000 clips opened the files
//! 10,000 times, and held the window almost four seconds.

use std::error::Error;

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_test_support::TempDir;
use disccraft_transcode::{converted_channels, head_reads, probe_seconds, probe_video};

/// `frames` NTSC pictures, each of one shade, with a GOP every 15.
fn video(frames: usize) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: disccraft_mpeg2venc::Standard::Ntsc,
        gop_size: 15,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })?;
    let mut stream = Vec::new();
    for frame in 0..frames {
        stream.extend(encoder.encode_frame(&disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![u8::try_from(40 + frame % 100)?; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        })?);
    }
    stream.extend(encoder.finish());
    Ok(stream)
}

#[test]
fn a_known_length_is_had_without_opening_the_file() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("asked-again")?;
    let file = dir.join("film.m2v");
    std::fs::write(&file, video(30)?)?;
    let probe = probe_video(&file)?;
    assert!(probe.seconds > 0.9 && probe.seconds < 1.1, "{probe:?}");

    let before = head_reads();
    for _ in 0..50 {
        assert!((probe_seconds(&file)? - probe.seconds).abs() < 1e-9);
    }
    assert_eq!(head_reads() - before, 0, "the file's head was read again");

    // What the probe says of its sound is as before.
    assert_eq!(probe_video(&file)?, probe);
    Ok(())
}

/// A WAV file of `channels` channels of 16-bit samples at 48 kHz, `frames` samples long, all silent.
fn wave(channels: u16, frames: u32) -> Vec<u8> {
    let block = u32::from(channels) * 2;
    let data = frames * block;
    let mut file = Vec::new();
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16_u32.to_le_bytes());
    file.extend_from_slice(&1_u16.to_le_bytes());
    file.extend_from_slice(&channels.to_le_bytes());
    file.extend_from_slice(&48_000_u32.to_le_bytes());
    file.extend_from_slice(&(48_000 * block).to_le_bytes());
    file.extend_from_slice(&u16::try_from(block).unwrap_or(4).to_le_bytes());
    file.extend_from_slice(&16_u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&data.to_le_bytes());
    file.resize(file.len() + data as usize, 0);
    file
}

#[test]
fn the_channels_of_a_files_sound_are_had_without_opening_it_again() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("channels-again")?;
    let file = dir.join("sound.wav");
    std::fs::write(&file, wave(2, 4_800))?;
    assert_eq!(converted_channels(&file, 0), 2);

    let before = head_reads();
    for _ in 0..50 {
        assert_eq!(converted_channels(&file, 0), 2);
    }
    assert_eq!(head_reads() - before, 0, "the file was opened again");

    // A file that is changed is looked at again.
    std::fs::write(&file, wave(6, 9_600))?;
    assert_eq!(converted_channels(&file, 0), 6);
    Ok(())
}

#[test]
fn whether_a_videos_sound_can_be_had_is_not_read_again() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("sound-again")?;
    let file = dir.join("film.m2v");
    std::fs::write(&file, video(30)?)?;
    let probe = probe_video(&file)?;

    let before = head_reads();
    for _ in 0..50 {
        assert_eq!(probe_video(&file)?, probe);
    }
    assert_eq!(head_reads() - before, 0, "the file's head was read again");
    Ok(())
}
