//! VBR 2 pass (M6.300): a second pass shares the sequence's bits by what the first pass measured, so a hard scene
//! gets more of them than one pass gives it, and the average stays near the target.

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, PictureStats};
use disccraft_mpeg2venc::{Frame420, Standard};

const WIDTH: usize = 720;
const HEIGHT: usize = 480;

/// A hard picture (a gradient under fresh noise of ±`amplitude` every picture) for `t` below `hard`, after that an
/// easy one (a still gradient).
fn picture(t: usize, hard: usize, amplitude: i32) -> Frame420 {
    let mut y = vec![0u8; WIDTH * HEIGHT];
    let mut seed = 0x2468_ace0u32 ^ (t as u32).wrapping_mul(0x9E37_79B9);
    for row in 0..HEIGHT {
        for col in 0..WIDTH {
            let base = 60 + (col * 100 / WIDTH) as i32 + (row * 40 / HEIGHT) as i32;
            let noise = if t >= hard {
                0
            } else {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as i32 % (2 * amplitude + 1) - amplitude
            };
            if let Some(pixel) = y.get_mut(row * WIDTH + col) {
                *pixel = (base + noise).clamp(16, 235) as u8;
            }
        }
    }
    let chroma = (WIDTH / 2) * (HEIGHT / 2);
    Frame420 {
        width: WIDTH as u16,
        height: HEIGHT as u16,
        y,
        cb: vec![120; chroma],
        cr: vec![136; chroma],
    }
}

fn config(bitrate: u32) -> EncoderConfig {
    EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate,
        max_bitrate: 9_800_000,
        wide: false,
        format: Default::default(),
        pulldown: false,
    }
}

/// Encodes `frames`; each picture's stats.
fn encode(encoder: &mut Encoder, frames: &[Frame420]) -> Result<Vec<PictureStats>, String> {
    frames
        .iter()
        .map(|frame| {
            encoder
                .encode_frame(frame)
                .map_err(|error| error.to_string())?;
            encoder.last_picture().ok_or_else(|| "no stats".to_string())
        })
        .collect()
}

fn mean_scale(stats: &[PictureStats]) -> f64 {
    stats
        .iter()
        .map(|picture| f64::from(disccraft_mpeg2venc::encoder::scale_of(picture.code)))
        .sum::<f64>()
        / stats.len().max(1) as f64
}

fn mean_code(stats: &[PictureStats]) -> f64 {
    stats
        .iter()
        .map(|picture| f64::from(picture.code))
        .sum::<f64>()
        / stats.len().max(1) as f64
}

#[test]
fn a_second_pass_gives_the_hard_scene_more_bits() -> Result<(), String> {
    // The hard scene first: one pass cannot know that an easy one follows and leaves it bits it does not need.
    let (hard, total) = (30, 60);
    let frames: Vec<Frame420> = (0..total).map(|t| picture(t, hard, 12)).collect();
    let bitrate = 2_500_000;

    let mut one = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    // M6.740: as a first pass measures (Test Model 5's rate control, one pass's before).
    one.set_first_pass();
    let first = encode(&mut one, &frames)?;

    let mut two = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    two.plan_second_pass(&first);
    let second = encode(&mut two, &frames)?;

    let bits =
        |stats: &[PictureStats]| stats.iter().map(|picture| picture.bits).sum::<u64>() as f64;
    let target = f64::from(bitrate) * 1001.0 / 30000.0 * total as f64;
    let (one_hard, two_hard) = (
        first.get(..hard).unwrap_or_default(),
        second.get(..hard).unwrap_or_default(),
    );
    eprintln!(
        "one pass: {:.0} bits ({:.2} of target), hard mean code {:.2}; two pass: {:.0} bits ({:.2}), hard mean code {:.2}",
        bits(&first),
        bits(&first) / target,
        mean_code(one_hard),
        bits(&second),
        bits(&second) / target,
        mean_code(two_hard),
    );
    // The average stays near the target.
    let ratio = bits(&second) / target;
    assert!((0.75..=1.25).contains(&ratio), "{ratio}");
    // The hard scene is quantised finer than one pass managed, with the easy scene's bits: by the scale, since the
    // codes' steps are smaller the finer they are (M6.646: with the trellis quantiser both passes are finer, scale
    // 14.3 and 12.8, codes 11.1 and 10.4; before it 19.7 and 17.2, codes 13.8 and 12.6).
    assert!(
        mean_scale(two_hard) < mean_scale(one_hard) * 0.95,
        "{} {}",
        mean_scale(two_hard),
        mean_scale(one_hard)
    );
    assert!(bits(two_hard) > bits(one_hard) * 1.2);
    Ok(())
}

/// Encodes `frames` with B pictures; each coded picture's stats, in coding order.
fn encode_with_b(encoder: &mut Encoder, frames: &[Frame420]) -> Result<Vec<PictureStats>, String> {
    let mut stats = Vec::new();
    for frame in frames {
        let coded = encoder
            .push_frame(frame, false)
            .map_err(|error| error.to_string())?;
        stats.extend(coded.iter().map(|picture| picture.stats));
    }
    let rest = encoder.flush().map_err(|error| error.to_string())?;
    stats.extend(rest.iter().map(|picture| picture.stats));
    Ok(stats)
}

/// The mean code of the pictures of one type (`intra`, `bidirectional`).
fn mean_code_of(stats: &[PictureStats], intra: bool, bidirectional: bool) -> f64 {
    let codes: Vec<f64> = stats
        .iter()
        .filter(|picture| (picture.intra, picture.bidirectional) == (intra, bidirectional))
        .map(|picture| f64::from(picture.code))
        .collect();
    codes.iter().sum::<f64>() / codes.len().max(1) as f64
}

/// M6.642: a second pass keeps one pass's steps between the picture types: the I pictures, which the others are
/// predicted from, quantised finest, the P pictures coarser and the B pictures, which nothing is predicted from,
/// coarsest. The plan had shared the bits by complexity alone and quantised the I pictures, the most complex,
/// coarsest (a DVD at 4 Mbit/s: I 30.2 dB, B 33.6 dB, 1 dB under another encoder).
#[test]
fn a_second_pass_keeps_the_types_steps() -> Result<(), String> {
    let total = 60;
    // Hard all through, so the types differ in complexity and not the scenes.
    let frames: Vec<Frame420> = (0..total).map(|t| picture(t, total, 12)).collect();
    let bitrate = 3_000_000;
    let mut one = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    // M6.740: as a first pass measures (Test Model 5's rate control, one pass's before).
    one.set_first_pass();
    one.set_b_frames(2);
    let first = encode_with_b(&mut one, &frames)?;
    let mut two = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    two.set_b_frames(2);
    two.plan_second_pass(&first);
    let second = encode_with_b(&mut two, &frames)?;
    let (i, p, b) = (
        mean_code_of(&second, true, false),
        mean_code_of(&second, false, false),
        mean_code_of(&second, false, true),
    );
    eprintln!("second pass mean codes: I {i:.2} P {p:.2} B {b:.2}");
    assert!(i < p && p < b, "I {i} P {p} B {b}");
    Ok(())
}

/// Encodes `frames` (the first starts a GOP) with B pictures and the look-ahead, `references` coded as reference pictures;
/// each coded picture's display number and stats, in coding order, and its data.
fn encode_as(
    encoder: &mut Encoder,
    frames: &[Frame420],
    references: Option<Vec<bool>>,
) -> Result<Vec<(u64, PictureStats, Vec<u8>)>, String> {
    use disccraft_mpeg2venc::encoder::GopStart;
    encoder.set_b_frames(2);
    encoder.set_look_ahead(true);
    if let Some(references) = references {
        encoder.set_references(references);
    }
    let mut coded = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let start = if index == 0 {
            GopStart::Closed
        } else {
            GopStart::Continue
        };
        coded.extend(
            encoder
                .push(frame, start)
                .map_err(|error| error.to_string())?,
        );
    }
    coded.extend(encoder.flush().map_err(|error| error.to_string())?);
    Ok(coded
        .into_iter()
        .map(|picture| (picture.display, picture.stats, picture.data))
        .collect())
}

/// M6.1260: pictures encoded again in the place of another encode's from a picture inside its GOP on (a chapter's group of
/// a Blu-ray Disc's video) are coded with its reference pictures, and their second pass aims each at what its own took
/// there and codes it no finer: the encode started its own pattern from the chapter, and a B picture where the other had a
/// P picture showed 5 to 7 lower VMAF.
#[test]
fn pictures_encoded_again_are_coded_as_another_encode_had_them() -> Result<(), String> {
    use disccraft_mpeg2venc::encoder::slice_code;
    let total = 15;
    let frames: Vec<Frame420> = (0..total).map(|t| picture(t, total, 12)).collect();
    let bitrate = 4_000_000;
    let mut long = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    let coded = encode_as(&mut long, &frames, None)?;
    // The long encode's pictures in display order, as the access units and their first slices tell of them.
    let mut another = vec![None; total];
    for (shown, stats, data) in &coded {
        let code = slice_code(data).ok_or("no slice")?;
        assert_eq!(code, stats.code.min(31));
        another[*shown as usize] = Some(PictureStats { code, ..*stats });
    }
    let another: Vec<PictureStats> = another
        .into_iter()
        .collect::<Option<_>>()
        .ok_or("a picture missing")?;
    // From picture 1 on (a B picture of the long encode's pattern), its first picture an I picture as the long one's.
    let from = 1;
    let mut like: Vec<PictureStats> = another[from..].to_vec();
    assert!(like[0].bidirectional, "{another:?}");
    like[0] = another[0];
    let references: Vec<bool> = like.iter().map(|picture| !picture.bidirectional).collect();
    let span = &frames[from..];

    // Without them, the encode makes its own pattern from its first picture.
    let mut own = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    let own = encode_as(&mut own, span, None)?;
    let referred = |coded: &[(u64, PictureStats, Vec<u8>)]| {
        let mut shown = vec![false; span.len()];
        for (display, stats, _) in coded {
            shown[*display as usize] = !stats.bidirectional;
        }
        shown
    };
    assert_ne!(referred(&own), references);

    let mut one = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    one.set_first_pass();
    let first = encode_as(&mut one, span, Some(references.clone()))?;
    assert_eq!(referred(&first), references);
    let first: Vec<PictureStats> = first.into_iter().map(|(_, stats, _)| stats).collect();
    let mut two = Encoder::new(config(bitrate)).map_err(|error| error.to_string())?;
    two.plan_second_pass_as(&first, &like);
    let second = encode_as(&mut two, span, Some(references.clone()))?;
    assert_eq!(referred(&second), references);
    for (display, stats, _) in &second {
        let other = &like[*display as usize];
        if (other.intra, other.bidirectional) == (stats.intra, stats.bidirectional) {
            assert!(
                stats.code >= other.code,
                "{display}: {} against {}",
                stats.code,
                other.code
            );
        }
    }
    Ok(())
}
