//! M6.1096: a film of HDR (HLG, PQ) or wide colours (BT.2020, Display P3) has the same colours wherever it is shown, and
//! those of a still of the same numbers: as its thumbnail, on a DVD, on a Blu-ray as H.264 and as MPEG-2, in its own size,
//! made smaller, with fields, and through RGB (the best scaling). Its numbers were taken for BT.709's: a red of SDR
//! BT.2020 came out 206 81 51, and half of PQ's white as white. ffmpeg makes the films and reads what was made of them
//! (skipped without it, AGENTS.md rule 9).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout
)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use disccraft_test_support::{TempDir, ffmpeg};
use disccraft_transcode::hd::{HdCodec, HdOptions, transcode_h264};
use disccraft_transcode::{
    RateMode, Rendering, TranscodeOptions, colours_read_otherwise, first_frame, has_wide_colours,
    has_wide_fields, is_bright_film, transcode_video,
};

/// The numbers of the film's 6 x 4 squares: greys, colours as a camera films them, and full ones.
const NUMBERS: [[f64; 3]; 24] = [
    [0.0, 0.0, 0.0],
    [0.1, 0.1, 0.1],
    [0.2, 0.2, 0.2],
    [0.3, 0.3, 0.3],
    [0.4, 0.4, 0.4],
    [0.5, 0.5, 0.5],
    [0.6, 0.6, 0.6],
    [0.7, 0.7, 0.7],
    [0.8, 0.8, 0.8],
    [0.9, 0.9, 0.9],
    [1.0, 1.0, 1.0],
    [0.55, 0.45, 0.4],
    [0.45, 0.35, 0.3],
    [0.3, 0.4, 0.5],
    [0.35, 0.45, 0.3],
    [0.6, 0.55, 0.4],
    [0.25, 0.3, 0.45],
    [0.5, 0.3, 0.35],
    [0.6, 0.2, 0.2],
    [0.2, 0.6, 0.2],
    [0.2, 0.2, 0.6],
    [0.6, 0.6, 0.2],
    [0.2, 0.6, 0.6],
    [0.6, 0.2, 0.6],
];

/// A kind of film: its name, ffmpeg's primaries, transfer and matrix with their code points (ITU-T H.273), its bits, and
/// how it is coded.
struct Kind {
    name: &'static str,
    primaries: (&'static str, u8),
    transfer: (&'static str, u8),
    matrix: &'static str,
    bits: u32,
    full: bool,
    interlaced: bool,
}

/// A film of [`NUMBERS`], `size` large.
fn film(ffmpeg: &Path, dir: &Path, kind: &Kind, size: (usize, usize)) -> PathBuf {
    let path = dir.join(format!("{}-{}.mov", kind.name, size.1));
    film_with(ffmpeg, &path, kind, size, ("libx264", &[]))
}

/// [`film`] at `path`, coded by ffmpeg's `codec` with `extra` arguments after its own.
fn film_with(
    ffmpeg: &Path,
    path: &Path,
    kind: &Kind,
    (width, height): (usize, usize),
    (codec, extra): (&str, &[&str]),
) -> PathBuf {
    let (red, blue) = match kind.matrix {
        "bt2020nc" => (0.2627, 0.0593),
        _ => (0.2126, 0.0722),
    };
    let top = f64::from((1u32 << kind.bits) - 1);
    let unit = f64::from(1u32 << (kind.bits - 8));
    let codes = NUMBERS.map(|[r, g, b]| {
        let y = red * r + (1.0 - red - blue) * g + blue * b;
        let (cb, cr) = ((b - y) / (2.0 - 2.0 * blue), (r - y) / (2.0 - 2.0 * red));
        if kind.full {
            [y * top, cb * top + 128.0 * unit, cr * top + 128.0 * unit]
        } else {
            [16.0 + 219.0 * y, 128.0 + 224.0 * cb, 128.0 + 224.0 * cr].map(|code| code * unit)
        }
    });
    let mut picture = Vec::new();
    for (plane, part) in [(0, 1), (1, 2), (2, 2)] {
        let (across, down) = (width / part, height / part);
        for (x, y) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
            let code = codes[y * 4 / down * 6 + x * 6 / across][plane]
                .round()
                .min(top) as u16;
            if kind.bits == 8 {
                picture.push(code as u8);
            } else {
                picture.extend(code.to_le_bytes());
            }
        }
    }
    let range = if kind.full { "pc" } else { "tv" };
    let order = if kind.interlaced { "tff" } else { "prog" };
    let tags = format!(
        "setparams=range={range}:color_primaries={}:color_trc={}:colorspace={}:field_mode={order}",
        kind.primaries.0, kind.transfer.0, kind.matrix
    );
    let mut coded = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-color_range", range])
        .args(["-f", "rawvideo", "-r", "30000/1001"])
        .args(["-s", &format!("{width}x{height}"), "-pix_fmt"])
        .arg(if kind.bits == 8 {
            "yuv420p"
        } else {
            "yuv420p10le"
        })
        .args(["-i", "-", "-vf", &tags, "-c:v", codec, "-crf", "4"])
        .args(if kind.interlaced {
            &["-flags", "+ildct+ilme"][..]
        } else {
            &[]
        })
        .args(extra)
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut raw = coded.stdin.take().unwrap();
    for _ in 0..12 {
        raw.write_all(&picture).unwrap();
    }
    drop(raw);
    assert!(coded.wait().unwrap().success(), "{}", kind.name);
    path.to_path_buf()
}

/// The same numbers as a still: a PNG that gives its colours by the film's code points.
fn still(dir: &Path, kind: &Kind) -> Vec<[f64; 3]> {
    let path = dir.join(format!("{}.png", kind.name));
    let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 24, 1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Sixteen);
    let mut writer = encoder.write_header().unwrap();
    let codes = [kind.primaries.1, kind.transfer.1, 0, 1];
    writer
        .write_chunk(png::chunk::ChunkType(*b"cICP"), &codes)
        .unwrap();
    let numbers = NUMBERS.iter().flatten();
    let numbers = numbers.flat_map(|number| ((number * 65_535.0).round() as u16).to_be_bytes());
    writer
        .write_image_data(&numbers.collect::<Vec<u8>>())
        .unwrap();
    writer.finish().unwrap();
    let shown = disccraft_photo::load_image(&path).unwrap();
    let pixels = shown.rgba.as_chunks::<4>().0.iter();
    pixels
        .map(|&[r, g, b, _]| [r, g, b].map(f64::from))
        .collect()
}

/// The middles of the squares of an RGB picture whose film fills the rows from `top` to `bottom`.
fn squares(rgb: &[u8], width: usize, (top, bottom): (usize, usize)) -> Vec<[f64; 3]> {
    (0..24)
        .map(|at| {
            let x = (2 * (at % 6) + 1) * width / 12;
            let y = top + (2 * (at / 6) + 1) * (bottom - top) / 8;
            let pixel = &rgb[(y * width + x) * 3..][..3];
            [pixel[0], pixel[1], pixel[2]].map(f64::from)
        })
        .collect()
}

/// What ffmpeg reads of the fourth picture of the stream `es`, a disc's of `matrix`, as RGB.
fn read(ffmpeg: &Path, es: &Path, (width, height): (usize, usize), matrix: &str) -> Vec<u8> {
    let filter = format!(
        "select=eq(n\\,3),scale=in_color_matrix={matrix}:in_range=tv:out_range=pc:\
         flags=accurate_rnd+full_chroma_int"
    );
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(es)
        .args([
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.stdout.len(),
        width * height * 3,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// The stream of `size` made of `film`.
fn disc(
    film: &Path,
    size: (u32, u32),
    codec: HdCodec,
    (best, interlaced): (bool, bool),
) -> PathBuf {
    let es = film.with_extension(format!("{}-{codec:?}-{best}-{interlaced}", size.1));
    let options = HdOptions {
        width: size.0,
        height: size.1,
        fps_num: 30_000,
        fps_den: 1001,
        target_kbps: 20_000,
        max_kbps: 30_000,
        codec,
        quality: 5,
        rendering: Rendering {
            max_quality: best,
            frame_blend: false,
        },
        mode: RateMode::Vbr,
        interlaced,
        wide: false,
        preset: Default::default(),
    };
    transcode_h264(film, &es, &es.with_extension("idx"), &options, &mut |_| {}).unwrap();
    es
}

#[test]
fn a_film_looks_the_same_everywhere_and_as_a_still() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("wide-colours").unwrap();
    let bt2020 = ("bt2020", 9);
    let of = |name, primaries, transfer, matrix, bits| Kind {
        name,
        primaries,
        transfer,
        matrix,
        bits,
        full: false,
        interlaced: false,
    };
    let hlg = ("arib-std-b67", 18);
    let pq = ("smpte2084", 16);
    let p3 = ("smpte432", 12);
    let mut worst = 0.0_f64;
    for kind in [
        of("hlg", bt2020, hlg, "bt2020nc", 10),
        of("pq", bt2020, pq, "bt2020nc", 10),
        of("sdr-bt2020", bt2020, ("bt2020-10", 14), "bt2020nc", 10),
        of("sdr-p3", p3, ("bt709", 1), "bt709", 8),
        of("pq-p3", p3, pq, "bt2020nc", 10),
        Kind {
            full: true,
            ..of("hlg-full", bt2020, hlg, "bt2020nc", 10)
        },
        Kind {
            interlaced: true,
            ..of("hlg-fields", bt2020, hlg, "bt2020nc", 10)
        },
        of("ordinary", ("bt709", 1), ("bt709", 1), "bt709", 8),
    ] {
        let want = still(&dir, &kind);
        let ordinary = kind.name == "ordinary";
        if ordinary {
            // The numbers themselves.
            assert_eq!(
                want,
                NUMBERS.map(|numbers| numbers.map(|number| (number * 255.0).round()))
            );
        }
        let mut check = |what: &str, got: Vec<[f64; 3]>| {
            for (at, (got, want)) in got.iter().zip(&want).enumerate() {
                for (got, want) in got.iter().zip(want) {
                    let off = (got - want).abs();
                    worst = worst.max(off);
                    // (The film's 8 or 10 bits, the conversion's grid, and the coded picture's 8.)
                    assert!(
                        off <= 9.0,
                        "{} {what}, square {at}: {got} for {want}",
                        kind.name
                    );
                }
            }
        };
        let sd = film(&ffmpeg, &dir, &kind, (720, 480));
        assert_eq!(has_wide_colours(&sd), !ordinary, "{}", kind.name);
        let (width, height, rgb) = first_frame(&sd).unwrap();
        assert_eq!((width, height), (720, 480));
        // (Square pixels on a 4:3 screen: between black bars.)
        let m2v = dir.join(format!("{}.m2v", kind.name));
        let _ = transcode_video(&sd, &m2v, &TranscodeOptions::default(), &mut |_| {}).unwrap();
        let dvd = read(&ffmpeg, &m2v, (720, 480), "smpte170m");
        check("thumbnail", squares(&rgb, 720, (27, 453)));
        check("DVD", squares(&dvd, 720, (27, 453)));
        let hd = film(&ffmpeg, &dir, &kind, (1920, 1080));
        for (size, codec, best) in [
            ((1920, 1080), HdCodec::H264, false),
            ((1920, 1080), HdCodec::Mpeg2, false),
            ((1280, 720), HdCodec::H264, false),
            ((1280, 720), HdCodec::H264, true),
        ] {
            if kind.interlaced && size.1 == 720 {
                continue;
            }
            let es = disc(&hd, size, codec, (best, kind.interlaced));
            let size = (size.0 as usize, size.1 as usize);
            let shown = read(&ffmpeg, &es, size, "bt709");
            check(
                &format!("{codec:?} {size:?} {best}"),
                squares(&shown, size.0, (0, size.1)),
            );
        }
    }
    println!("at most {worst} codes off");
}

/// The MOV at `path` with a box that says its brightest pixel is of `nits` cd/m² (CTA-861.3's MaxCLL; ISO/IEC 14496-12's
/// `clli`, in the video's sample entry).
fn with_light(path: &Path, nits: u16) -> PathBuf {
    let mut data = std::fs::read(path).unwrap();
    let mut from = 0;
    let mut entry = 0..0;
    // (What the boxes around it are in: each is 12 bytes longer.)
    for name in [
        b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"avc1",
    ] {
        let at = data[from..].windows(4).position(|code| code == name);
        let at = from + at.unwrap();
        let size = u32::from_be_bytes(data[at - 4..at].try_into().unwrap());
        data[at - 4..at].copy_from_slice(&(size + 12).to_be_bytes());
        entry = at - 4..at - 4 + size as usize;
        from = at + 4;
    }
    let mut light = 12_u32.to_be_bytes().to_vec();
    light.extend(b"clli");
    light.extend(nits.to_be_bytes());
    light.extend(400_u16.to_be_bytes());
    let _ = data.splice(entry.end..entry.end, light).count();
    // (The pictures are in front of the boxes: nothing that says where they are changes.)
    let pictures = data.windows(4).position(|code| code == b"mdat").unwrap();
    assert!(pictures < entry.start);
    let made = path.with_extension(format!("{nits}.mov"));
    std::fs::write(&made, data).unwrap();
    made
}

/// M6.1123: an HDR film that says that it has light of 4,000 cd/m² keeps what is above 600 cd/m² apart, as a thumbnail, on a
/// DVD and on a Blu-ray, in the colours of that light; one that says 1,000 or nothing stays as it was, to the byte.
#[test]
fn a_film_of_more_light_keeps_its_highlights() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("bright-film").unwrap();
    let kind = Kind {
        name: "pq",
        primaries: ("bt2020", 9),
        transfer: ("smpte2084", 16),
        matrix: "bt2020nc",
        bits: 10,
        full: false,
        interlaced: false,
    };
    let dvd = |film: &Path| {
        let m2v = film.with_extension("m2v");
        let _ = transcode_video(film, &m2v, &TranscodeOptions::default(), &mut |_| {}).unwrap();
        m2v
    };
    let silent = film(&ffmpeg, &dir, &kind, (720, 480));
    let silent_hd = film(&ffmpeg, &dir, &kind, (1920, 1080));
    let (_, _, plain) = first_frame(&silent).unwrap();
    let before = std::fs::read(dvd(&silent)).unwrap();
    assert!(!is_bright_film(&silent));
    let usual = with_light(&silent, 1000);
    assert!(has_wide_colours(&usual) && !is_bright_film(&usual));
    assert!(first_frame(&usual).unwrap().2 == plain);
    assert!(std::fs::read(dvd(&usual)).unwrap() == before);

    let bright = with_light(&silent, 4000);
    assert!(has_wide_colours(&bright) && is_bright_film(&bright));
    let color = filmcraft_color::ColorInfo {
        primaries: filmcraft_color::Primaries::Bt2020,
        transfer: filmcraft_color::Transfer::Pq,
        ..filmcraft_color::ColorInfo::SRGB_FULL
    };
    let wide = disccraft_photo::WideColours::up_to(color, Some(4000.0)).unwrap();
    let want = NUMBERS.map(|numbers| {
        let shown = wide.shown(numbers.map(|number| number as f32));
        shown.map(|value| f64::from(value * 255.0))
    });
    let hd = with_light(&silent_hd, 4000);
    let hd = |codec| disc(&hd, (1920, 1080), codec, (false, false));
    let disc = read(&ffmpeg, &dvd(&bright), (720, 480), "smpte170m");
    for (what, got) in [
        (
            "thumbnail",
            squares(&first_frame(&bright).unwrap().2, 720, (27, 453)),
        ),
        ("DVD", squares(&disc, 720, (27, 453))),
        (
            "H.264",
            squares(
                &read(&ffmpeg, &hd(HdCodec::H264), (1920, 1080), "bt709"),
                1920,
                (0, 1080),
            ),
        ),
        (
            "MPEG-2",
            squares(
                &read(&ffmpeg, &hd(HdCodec::Mpeg2), (1920, 1080), "bt709"),
                1920,
                (0, 1080),
            ),
        ),
    ] {
        for (at, (got, want)) in got.iter().zip(&want).enumerate() {
            for (got, want) in got.iter().zip(want) {
                assert!(
                    (got - want).abs() <= 9.0,
                    "{what}, square {at}: {got}, {want}"
                );
            }
        }
        // The greys of 0.7 (620 cd/m²) and 0.8 (1,600).
        assert!(got[7][1] + 5.0 < got[8][1], "{what}: {got:?}");
    }
    let white = squares(&plain, 720, (27, 453));
    assert!((white[7][1] - white[8][1]).abs() <= 1.0, "{white:?}");
}

/// ffmpeg's copy of the stream of `from` into `to`, with `how` before it.
fn copied(ffmpeg: &Path, from: &Path, to: &Path, how: &[&str]) -> PathBuf {
    let ok = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(from)
        .args(["-c", "copy"])
        .args(how)
        .arg(to)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{}", to.display());
    to.to_path_buf()
}

/// M6.1513: a film of PQ whose file says nothing of its light but whose stream does (SEI messages before its first
/// picture: a mastering display and a MaxCLL of 4,000 cd/m²), in H.264 and HEVC, in a MOV or an MP4, a transport stream
/// of 188-byte and of 192-byte packets and a Matroska file, keeps what is above 600 cd/m² apart as one whose file says it
/// (M6.1123): as a thumbnail and on a DVD. It had been taken for one of 1,000 cd/m², its highlights all white. One whose
/// stream says 1,000 stays as one that says nothing.
#[test]
fn a_film_whose_stream_says_its_light_keeps_its_highlights() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("stream-light").unwrap();
    let kind = Kind {
        name: "pq",
        primaries: ("bt2020", 9),
        transfer: ("smpte2084", 16),
        matrix: "bt2020nc",
        bits: 10,
        full: false,
        interlaced: false,
    };
    let size = (720, 480);
    // SMPTE ST 2086's display of BT.2020's primaries and D65, at `nits` and 0.005 cd/m²; MaxCLL `nits`, MaxFALL 400.
    let display = |nits: u32| {
        format!(
            "G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L({},50)",
            nits * 10_000
        )
    };
    let h264 = |name: &str, nits: u32| {
        let params = format!("mastering-display={}:cll={nits},400", display(nits));
        let path = dir.join(name);
        film_with(
            &ffmpeg,
            &path,
            &kind,
            size,
            ("libx264", &["-x264-params", params.as_str()]),
        )
    };
    let hevc = |name: &str, nits: u32| {
        let params = format!(
            "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:\
             master-display={}:max-cll={nits},400",
            display(nits)
        );
        let path = dir.join(name);
        film_with(
            &ffmpeg,
            &path,
            &kind,
            size,
            ("libx265", &["-x265-params", params.as_str()]),
        )
    };
    let plain = film(&ffmpeg, &dir, &kind, size);
    let mov = h264("said.mov", 4000);
    let mp4 = hevc("said.mp4", 4000);
    // (The files say nothing of it: no `clli` or `mdcv` box.)
    for file in [&mov, &mp4] {
        let bytes = std::fs::read(file).unwrap();
        let has = |kind: &[u8]| bytes.windows(4).any(|at| at == kind);
        assert!(!has(b"clli") && !has(b"mdcv"), "{}", file.display());
    }
    let films = [
        mov.clone(),
        copied(&ffmpeg, &mov, &dir.join("said.ts"), &["-f", "mpegts"]),
        copied(
            &ffmpeg,
            &mov,
            &dir.join("said.m2ts"),
            &["-f", "mpegts", "-mpegts_m2ts_mode", "1"],
        ),
        copied(&ffmpeg, &mov, &dir.join("said.mkv"), &[]),
        mp4.clone(),
        copied(&ffmpeg, &mp4, &dir.join("said-hevc.mkv"), &[]),
    ];
    let color = filmcraft_color::ColorInfo {
        primaries: filmcraft_color::Primaries::Bt2020,
        transfer: filmcraft_color::Transfer::Pq,
        ..filmcraft_color::ColorInfo::SRGB_FULL
    };
    let wide = disccraft_photo::WideColours::up_to(color, Some(4000.0)).unwrap();
    let want = NUMBERS.map(|numbers| {
        let shown = wide.shown(numbers.map(|number| number as f32));
        shown.map(|value| f64::from(value * 255.0))
    });
    let near = |what: &str, got: &[[f64; 3]]| {
        for (at, (got, want)) in got.iter().zip(&want).enumerate() {
            for (got, want) in got.iter().zip(want) {
                assert!(
                    (got - want).abs() <= 9.0,
                    "{what}, square {at}: {got}, {want}"
                );
            }
        }
        // The greys of 0.7 (620 cd/m²) and 0.8 (1,600).
        assert!(got[7][1] + 5.0 < got[8][1], "{what}: {got:?}");
    };
    for film in &films {
        let what = film.file_name().unwrap().to_string_lossy().into_owned();
        assert!(has_wide_colours(film) && is_bright_film(film), "{what}");
        near(
            &what,
            &squares(&first_frame(film).unwrap().2, 720, (27, 453)),
        );
    }
    let m2v = dir.join("said.m2v");
    let _ = transcode_video(&films[1], &m2v, &TranscodeOptions::default(), &mut |_| {}).unwrap();
    near(
        "DVD",
        &squares(&read(&ffmpeg, &m2v, size, "smpte170m"), 720, (27, 453)),
    );

    let plain = squares(&first_frame(&plain).unwrap().2, 720, (27, 453));
    assert!((plain[7][1] - plain[8][1]).abs() <= 1.0, "{plain:?}");
    for film in [h264("usual.mov", 1000), hevc("usual.mp4", 1000)] {
        assert!(has_wide_colours(&film) && !is_bright_film(&film));
        let usual = squares(&first_frame(&film).unwrap().2, 720, (27, 453));
        for (usual, plain) in usual.iter().zip(&plain) {
            for (usual, plain) in usual.iter().zip(plain) {
                assert!((usual - plain).abs() <= 1.0, "{usual} {plain}");
            }
        }
    }
}

/// The chroma of a picture of `size` whose top field (its even lines) is `top` and whose bottom field is `bottom` (10-bit
/// Cb and Cr), with a luma of 512, 12 times, as raw 10-bit 4:2:0 (13818-2 6.1.1.8: a chroma line of an interlaced frame
/// is of one field).
fn of_two_fields((width, height): (usize, usize), top: [u16; 2], bottom: [u16; 2]) -> Vec<u8> {
    let mut picture = Vec::new();
    picture.extend(std::iter::repeat_n(512_u16.to_le_bytes(), width * height).flatten());
    for plane in 0..2 {
        for line in 0..height / 2 {
            let value = if line % 2 == 0 {
                top[plane]
            } else {
                bottom[plane]
            };
            picture.extend(std::iter::repeat_n(value.to_le_bytes(), width / 2).flatten());
        }
    }
    picture.repeat(12)
}

/// The mean Cb and Cr of the top field's lines and of the bottom field's, in the middle of the fourth picture of `es`
/// (`size`), as ffmpeg reads them with the fields' chroma apart.
fn field_chroma(ffmpeg: &Path, es: &Path, (width, height): (usize, usize)) -> [[f64; 2]; 2] {
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(es)
        .args([
            "-vf",
            "select=eq(n\\,3),scale=interl=1:flags=neighbor,format=yuv444p",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    let samples = out.stdout;
    assert_eq!(samples.len(), width * height * 3);
    [0, 1].map(|field| {
        [1, 2].map(|plane| {
            let lines: Vec<usize> = (height / 4..3 * height / 4)
                .filter(|line| line % 2 == field)
                .collect();
            let sum: f64 = lines
                .iter()
                .map(|line| f64::from(samples[plane * width * height + line * width + width / 2]))
                .sum();
            sum / lines.len() as f64
        })
    })
}

/// M6.1513: an interlaced HLG film whose two fields have colours of their own (a red top field over a blue bottom one, as
/// where a coloured edge moves between them) keeps each field's colours, those of a film of that field's colour alone: on
/// a DVD and on a Blu-ray (H.264 and MPEG-2, and with the best scaling). The two had been mixed (on a DVD both fields
/// came out 113 / 164.5, the bottom one half red).
#[test]
fn the_fields_of_an_interlaced_hdr_film_keep_their_colours() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("wide-fields").unwrap();
    fields_keep_their_colours(&ffmpeg, dir.path(), Graded::Hlg);
}

/// M6.1520: and those of an interlaced PQ film whose stream says it is as bright as 4,000 cd/m² (M6.1513's bright film,
/// whose pictures are made BT.709's behind the reader, [`is_bright_film`]): they had been made a frame at a time, its
/// fields mixed (on a DVD the two fields' Cb / Cr came out 97.5 / 203.7 and 97.2 / 203.5, for 126 / 223 and 49 / 132).
#[test]
fn the_fields_of_an_interlaced_bright_film_keep_their_colours() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("bright-fields").unwrap();
    fields_keep_their_colours(&ffmpeg, dir.path(), Graded::BrightPq);
}

/// How the films of [`fields_keep_their_colours`] are graded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Graded {
    /// HLG.
    Hlg,
    /// PQ, its stream saying (SEI) a mastering display and a MaxCLL of 4,000 cd/m².
    BrightPq,
}

/// [`the_fields_of_an_interlaced_hdr_film_keep_their_colours`] of films graded as `graded`.
fn fields_keep_their_colours(ffmpeg: &Path, dir: &Path, graded: Graded) {
    let (red, blue): ([u16; 2], [u16; 2]) = ([512, 700], [400, 512]);
    let (transfer, light): (&str, &[&str]) = match graded {
        Graded::Hlg => ("arib-std-b67", &[]),
        Graded::BrightPq => (
            "smpte2084",
            &[
                "-x264-params",
                "mastering-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(40000000,50):\
                 cll=4000,400",
            ],
        ),
    };
    let coded = |name: &str,
                 size: (usize, usize),
                 (top, bottom): ([u16; 2], [u16; 2]),
                 interlaced: bool| {
        let path = dir.join(name);
        let order = if interlaced { "tff" } else { "prog" };
        let tags = format!(
            "setparams=range=tv:color_primaries=bt2020:color_trc={transfer}:colorspace=bt2020nc:field_mode={order}"
        );
        let mut coding = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "rawvideo", "-r", "30000/1001"])
            .args([
                "-s",
                &format!("{}x{}", size.0, size.1),
                "-pix_fmt",
                "yuv420p10le",
            ])
            .args(["-i", "-", "-vf", &tags, "-c:v", "libx264", "-crf", "2"])
            .args(if interlaced {
                &["-flags", "+ildct+ilme"][..]
            } else {
                &[]
            })
            .args(light)
            .arg(&path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        coding
            .stdin
            .take()
            .unwrap()
            .write_all(&of_two_fields(size, top, bottom))
            .unwrap();
        assert!(coding.wait().unwrap().success(), "{name}");
        path
    };
    let near = |what: &str, got: [[f64; 2]; 2], want: [[f64; 2]; 2]| {
        for (field, (got, want)) in got.iter().zip(&want).enumerate() {
            for (got, want) in got.iter().zip(want) {
                assert!(
                    (got - want).abs() <= 3.0,
                    "{what}, field {field}: {got:?} for {want:?}"
                );
            }
        }
    };
    let sd = (720, 480);
    let dvd = |film: &Path| {
        let m2v = film.with_extension("m2v");
        let _ = transcode_video(film, &m2v, &TranscodeOptions::default(), &mut |_| {}).unwrap();
        field_chroma(ffmpeg, &m2v, sd)
    };
    let alone = |colour| {
        let film = coded("alone.mov", sd, (colour, colour), false);
        dvd(&film)[0]
    };
    let want = [alone(red), alone(blue)];
    let fields = coded("fields.mov", sd, (red, blue), true);
    assert_eq!(is_bright_film(&fields), graded == Graded::BrightPq);
    // Such a film is converted again (its name says so), and a progressive one is not.
    assert!(has_wide_fields(&fields));
    assert!(!has_wide_fields(&coded(
        "progressive.mov",
        sd,
        (red, blue),
        false
    )));
    near("DVD", dvd(&fields), want);

    let hd = (1920, 1080);
    let alone = |colour| {
        let film = coded("alone-hd.mov", hd, (colour, colour), false);
        let es = disc(&film, (1920, 1080), HdCodec::H264, (false, false));
        field_chroma(ffmpeg, &es, hd)[0]
    };
    let want = [alone(red), alone(blue)];
    let film = coded("fields-hd.mov", hd, (red, blue), true);
    for (codec, best) in [
        (HdCodec::H264, false),
        (HdCodec::Mpeg2, false),
        (HdCodec::H264, true),
    ] {
        let es = disc(&film, (1920, 1080), codec, (best, true));
        near(
            &format!("{codec:?} {best}"),
            field_chroma(ffmpeg, &es, hd),
            want,
        );
    }
}

/// A film of [`NUMBERS`] at `path` in RGB, `width` x `height`, coded by ffmpeg with `codec`.
fn rgb_film(
    ffmpeg: &Path,
    path: &Path,
    kind: &Kind,
    (width, height): (usize, usize),
    codec: &[&str],
) {
    let mut picture = Vec::new();
    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        let numbers = NUMBERS[y * 4 / height * 6 + x * 6 / width];
        picture.extend(numbers.map(|number| (number * 255.0).round() as u8));
    }
    let tags = format!(
        "setparams=range=pc:color_primaries={}:color_trc={}:colorspace=gbr",
        kind.primaries.0, kind.transfer.0
    );
    let mut coded = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "rawvideo", "-r", "30000/1001"])
        .args(["-s", &format!("{width}x{height}")])
        .args(["-pix_fmt", "rgb24", "-i", "-"])
        .args(["-vf", &tags])
        .args(codec)
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut raw = coded.stdin.take().unwrap();
    for _ in 0..12 {
        raw.write_all(&picture).unwrap();
    }
    drop(raw);
    assert!(coded.wait().unwrap().success(), "{}", path.display());
}

/// M6.1581: a film of 8-bit RGB (FFV1, HuffYUV, UT Video, PNG, QuickTime Animation, Hap) in a file that says PQ, HLG or Display
/// P3 has the colours of a still of the same numbers, as a thumbnail and on a DVD, and what was made of it is made again:
/// its numbers were taken for sRGB's. One that says BT.709 has its numbers as before, and one of 10 bits its colours: what
/// was made of them is kept (but in a QuickTime file whose box names no matrix: the next test).
#[test]
fn a_film_of_8_bit_rgb_has_the_colours_its_file_says() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("rgb-films").unwrap();
    let of = |name, primaries, transfer| Kind {
        name,
        primaries,
        transfer,
        matrix: "gbr",
        bits: 8,
        full: true,
        interlaced: false,
    };
    let bt2020 = ("bt2020", 9);
    let pq = of("rgb-pq", bt2020, ("smpte2084", 16));
    let hlg = of("rgb-hlg", bt2020, ("arib-std-b67", 18));
    let p3 = of("rgb-p3", ("smpte432", 12), ("bt709", 1));
    let ordinary = of("rgb-709", ("bt709", 1), ("bt709", 1));
    let ffv1 = |pixels| ["-c:v", "ffv1", "-level", "3", "-pix_fmt", pixels];
    let (bgr0, bgra, gbrp10) = (ffv1("bgr0"), ffv1("bgra"), ffv1("gbrp10le"));
    let huffyuv = ["-c:v", "huffyuv", "-pix_fmt", "rgb24"];
    let ut = ["-c:v", "utvideo", "-pix_fmt", "gbrp"];
    let png = ["-c:v", "png", "-pix_fmt", "rgb24"];
    let animation = ["-c:v", "qtrle", "-pix_fmt", "rgb24"];
    let hap = ["-c:v", "hap", "-pix_fmt", "rgba"];
    let mut wrong = Vec::new();
    for (name, kind, codec, again) in [
        ("ffv1-pq.mkv", &pq, &bgr0[..], true),
        ("ffv1-pq.mov", &pq, &bgr0, true),
        ("ffv1-hlg.mkv", &hlg, &bgra, true),
        ("ffv1-p3.mkv", &p3, &bgr0, true),
        ("ffv1-pq-10.mkv", &pq, &gbrp10, false),
        ("ffv1-pq-10.mov", &pq, &gbrp10, true),
        ("ffv1-709.mkv", &ordinary, &bgr0, false),
        ("huffyuv-pq.mkv", &pq, &huffyuv, true),
        ("ut-hlg.mkv", &hlg, &ut, true),
        ("ut-pq.mov", &pq, &ut, true),
        ("png-pq.mov", &pq, &png, true),
        ("animation-hlg.mov", &hlg, &animation, true),
        ("animation-709.mov", &ordinary, &animation, false),
        ("hap-pq.mov", &pq, &hap, true),
    ] {
        let path = dir.join(name);
        rgb_film(&ffmpeg, &path, kind, (720, 480), codec);
        let is_ordinary = kind.name == ordinary.name;
        let wide = has_wide_colours(&path);
        if wide == is_ordinary {
            wrong.push(format!("{name}: wide {wide}"));
        }
        if colours_read_otherwise(&path) != again {
            wrong.push(format!("{name}: made again {}", !again));
        }
        let m2v = dir.join(format!("{name}.m2v"));
        let _ = transcode_video(&path, &m2v, &TranscodeOptions::default(), &mut |_| {}).unwrap();
        let dvd = read(&ffmpeg, &m2v, (720, 480), "smpte170m");
        let shown = first_frame(&path).unwrap().2;
        let want = still(&dir, kind);
        for (what, rgb, most) in [("thumbnail", shown, 9.0), ("DVD", dvd, 9.0)] {
            let got = squares(&rgb, 720, (27, 453));
            let pairs = got.iter().flatten().zip(want.iter().flatten());
            let off = pairs.map(|(got, want)| (got - want).abs());
            let off = off.fold(0.0, f64::max);
            println!("{name} {what}: at most {off} codes off");
            if off > most {
                wrong.push(format!("{name}: the {what} is {off} codes off"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// M6.1581: RGB in a QuickTime or MP4 file has its colours whatever matrix and range the file's `colr` box says of it (RGB
/// has none, and the media reader puts the box's over the pictures'), with 8 bits and 10, in SD and HD, and without a box:
/// as a thumbnail, on a DVD and on a Blu-ray. RGB of 10 bits was made in BT.709's matrix at 16-235 whatever the box said
/// (an ordinary film's up to 22 codes off in an MP4), and is made again where the box says otherwise.
#[test]
fn rgb_in_a_quicktime_file_keeps_its_colours_under_any_box() {
    let Some(ffmpeg) = ffmpeg() else {
        println!("skipped: ffmpeg not found");
        return;
    };
    let dir = TempDir::new("rgb-boxes").unwrap();
    let of = |name, primaries, transfer| Kind {
        name,
        primaries,
        transfer,
        matrix: "gbr",
        bits: 8,
        full: true,
        interlaced: false,
    };
    let pq = of("rgb-pq", ("bt2020", 9), ("smpte2084", 16));
    let ordinary = of("rgb-709", ("bt709", 1), ("bt709", 1));
    let mut wrong = Vec::new();
    for (kind, pixels) in [(&pq, "bgr0"), (&pq, "gbrp10le"), (&ordinary, "gbrp10le")] {
        let want = still(&dir, kind);
        for size in [(720, 480), (1280, 720)] {
            for extension in ["mov", "mp4"] {
                let made = dir.join(format!("{}-{pixels}-{}.{extension}", kind.name, size.1));
                let codec = ["-c:v", "ffv1", "-level", "3", "-pix_fmt", pixels];
                rgb_film(&ffmpeg, &made, kind, size, &codec);
                let bytes = std::fs::read(&made).unwrap();
                let at = bytes.windows(4).position(|code| code == b"colr").unwrap();
                // Its matrix: BT.709's, BT.601's, BT.2020's, none, and no box at all.
                for matrix in [1, 6, 9, 2, 0] {
                    if (matrix, kind.name) == (0, "rgb-pq") {
                        continue;
                    }
                    let mut bytes = bytes.clone();
                    if matrix == 0 {
                        bytes[at..at + 4].copy_from_slice(b"free");
                    } else {
                        bytes[at + 12..at + 14].copy_from_slice(&[0, matrix]);
                    }
                    let name = format!("{}-{matrix}.{extension}", made.display());
                    std::fs::write(&name, bytes).unwrap();
                    let (width, height, shown) = first_frame(Path::new(&name)).unwrap();
                    assert_eq!((width, height), (720, 480));

                    let coded = if pixels == "bgr0" {
                        None
                    } else if size.1 == 480 {
                        let m2v = format!("{name}.m2v");
                        let (input, output) = (Path::new(&name), Path::new(&m2v));
                        let options = TranscodeOptions::default();
                        let _ = transcode_video(input, output, &options, &mut |_| {}).unwrap();
                        Some(read(&ffmpeg, output, size, "smpte170m"))
                    } else {
                        let es = disc(Path::new(&name), (1280, 720), HdCodec::H264, (false, false));
                        Some(read(&ffmpeg, &es, size, "bt709"))
                    };
                    let of = format!("{} {pixels} {size:?} {extension} {matrix}", kind.name);
                    for (what, rgb) in [("thumbnail", Some(shown)), ("disc", coded)] {
                        let Some(rgb) = rgb else { continue };
                        let hd = size.1 == 720;
                        // (A thumbnail and the DVD are 4:3: between black bars.)
                        let (across, rows) = match what {
                            "disc" if hd => (size.0, (0, size.1)),
                            _ if hd => (720, (60, 420)),
                            _ => (720, (27, 453)),
                        };
                        let got = squares(&rgb, across, rows);
                        let pairs = got.iter().flatten().zip(want.iter().flatten());
                        let off = pairs.map(|(got, want)| (got - want).abs());
                        let off = off.fold(0.0, f64::max);
                        println!("{of} {what}: at most {off} codes off");
                        // (As in the test of the films in Y'CbCr.)
                        if off > 9.0 {
                            wrong.push(format!("{of}: the {what} is {off} codes off"));
                        }
                    }
                    let by_709 = matches!((matrix, size.1), (0 | 1, _) | (2, 720));
                    let kept = matrix == 0 || (by_709 && extension == "mov");
                    let again = colours_read_otherwise(Path::new(&name));
                    if again != (pixels == "bgr0" || !kept) {
                        wrong.push(format!("{of}: made again {again}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
