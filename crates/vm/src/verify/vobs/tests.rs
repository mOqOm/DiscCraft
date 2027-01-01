//! M6.1775: the VOBs' video against the video attributes of their domains.

use super::super::{Out, Severity};
use super::{Form, check, next_start};
use crate::files::DiscFiles;
use disccraft_ifo::{Resolution, Standard, VideoAttr};
use disccraft_test_support::TempDir;
use std::path::Path;

const MPEG2: bool = true;
const MPEG1: bool = false;

/// A sequence header (and of MPEG-2 its extension), a group of pictures, and `pictures` pictures with a slice each.
fn group((wide, tall): (u32, u32), aspect: u8, rate: u8, mpeg2: bool, pictures: usize) -> Vec<u8> {
    let (low_wide, low_tall) = (wide & 0xFFF, tall & 0xFFF);
    let mut out = vec![
        0,
        0,
        1,
        0xB3,
        (low_wide >> 4) as u8,
        ((low_wide & 0x0F) << 4 | low_tall >> 8) as u8,
        (low_tall & 0xFF) as u8,
        aspect << 4 | rate,
        // 18 bits of the bit rate, a marker, 10 of the buffer, constrained_parameters_flag and no matrices.
        0x10,
        0x00,
        0x23,
        0x80,
    ];
    if mpeg2 {
        let (high_wide, high_tall) = (wide >> 12 & 0x03, tall >> 12 & 0x03);
        out.extend([
            0,
            0,
            1,
            0xB5,
            0x14,
            0x82 | (high_wide >> 1) as u8,
            ((high_wide & 1) << 7 | high_tall << 5) as u8,
            0x01,
            0x00,
            0x00,
        ]);
        // A sequence display extension, which changes nothing.
        out.extend([
            0, 0, 1, 0xB5, 0x23, 0x05, 0x05, 0x05, 0x0B, 0x42, 0x12, 0x00,
        ]);
    }
    out.extend([0, 0, 1, 0xB8, 0x00, 0x08, 0x00, 0x00]);
    for _ in 0..pictures {
        out.extend([0, 0, 1, 0x00, 0x00, 0x0F, 0xFF, 0xF8]);
        out.extend([0, 0, 1, 0x01, 0x12, 0x34, 0x56, 0x78, 0x9A]);
    }
    out
}

/// `video` in packs of one video PES packet each with at most `each` bytes of it, and a NAV-like pack first.
fn packs(video: &[u8], each: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let header = |out: &mut Vec<u8>| {
        out.extend([
            0, 0, 1, 0xBA, 0x44, 0x00, 0x04, 0x00, 0x04, 0x01, 0x01, 0x89, 0xC3, 0xF8,
        ]);
    };
    let pad = |out: &mut Vec<u8>, start: usize| {
        let left = 2048 - (out.len() - start) - 6;
        out.extend([0, 0, 1, 0xBE]);
        out.extend((left as u16).to_be_bytes());
        out.extend(std::iter::repeat_n(0xFF, left));
    };
    let start = out.len();
    header(&mut out);
    out.extend([0, 0, 1, 0xBF, 0x03, 0xD4]);
    out.extend(std::iter::repeat_n(0, 0x3D4));
    pad(&mut out, start);
    for piece in video.chunks(each.clamp(1, 2000)) {
        let start = out.len();
        header(&mut out);
        out.extend([0, 0, 1, 0xE0]);
        out.extend(((piece.len() + 8) as u16).to_be_bytes());
        out.extend([0x81, 0x80, 0x05, 0x21, 0x00, 0x01, 0x00, 0x01]);
        out.extend_from_slice(piece);
        pad(&mut out, start);
    }
    out
}

fn attributes(standard: Standard, wide: bool, resolution: Resolution, mpeg1: bool) -> [u8; 2] {
    VideoAttr {
        standard,
        wide,
        resolution,
        mpeg1,
    }
    .to_bytes()
}

/// An IFO of `kind` (`VMG`, `VTS`) with its video attributes at 0x100 (and 0x200).
fn ifo(kind: &str, menus: [u8; 2], titles: [u8; 2]) -> Vec<u8> {
    let mut data = vec![0; 0x800];
    data[..12].copy_from_slice(format!("DVDVIDEO-{kind}").as_bytes());
    data[0x100..0x102].copy_from_slice(&menus);
    data[0x200..0x202].copy_from_slice(&titles);
    data
}

/// What the check of the VOBs of the folder `dir` finds: each problem as (severity, file, object, message), and the facts.
fn checked(dir: &Path) -> (Vec<(Severity, String, String, String)>, Vec<Vec<String>>) {
    let mut out = Out::default();
    check(&DiscFiles::folder(dir), &mut out);
    let problems = out.problems.iter().map(|problem| {
        assert_eq!(problem.kind, "headers", "{problem:?}");
        (
            problem.severity,
            problem.file.clone(),
            problem.object.clone(),
            problem.message.clone(),
        )
    });
    let facts = out.streams.iter().map(|facts| {
        let mut lines = vec![facts.file.clone()];
        lines.extend(facts.lines.iter().cloned());
        lines
    });
    (problems.collect(), facts.collect())
}

const PAL_43: (Standard, bool, Resolution, bool) = (Standard::Pal, false, Resolution::Full, false);
const PAL_169: (Standard, bool, Resolution, bool) = (Standard::Pal, true, Resolution::Full, false);

fn put(dir: &Path, name: &str, data: &[u8]) {
    std::fs::write(dir.join(name), data).unwrap();
}

fn of((standard, wide, resolution, mpeg1): (Standard, bool, Resolution, bool)) -> [u8; 2] {
    attributes(standard, wide, resolution, mpeg1)
}

#[test]
fn start_codes_are_found_past_their_neighbours() {
    let data = [0, 0, 0, 1, 0xB3, 7, 1, 0, 0, 1, 0, 0, 0, 0, 1, 0xB8];
    assert_eq!(next_start(&data, 0), Some(1));
    assert_eq!(next_start(&data, 2), Some(7));
    assert_eq!(next_start(&data, 8), Some(12));
    assert_eq!(next_start(&data, 13), None);
    assert_eq!(next_start(&[0, 1], 0), None);
    assert_eq!(next_start(&[], 0), None);
}

#[test]
fn a_header_and_its_extension_are_read() {
    let bytes = group((1920, 1088), 3, 4, MPEG2, 1);
    let header = Form::of_header(&bytes[4..]).unwrap();
    assert_eq!(header.size, (1920, 1088));
    assert_eq!((header.aspect, header.rate, header.mpeg2), (3, 4, false));
    let form = header.extended(&bytes[16..]).unwrap();
    assert_eq!(
        (form.size, form.mpeg2, form.rate_extension),
        ((1920, 1088), true, (0, 0))
    );
    // Sizes past 12 bits, in the extension.
    let bytes = group((4096 + 16, 8192 + 32), 3, 4, MPEG2, 1);
    let form = Form::of_header(&bytes[4..])
        .unwrap()
        .extended(&bytes[16..])
        .unwrap();
    assert_eq!(form.size, (4096 + 16, 8192 + 32));
    assert_eq!(Form::of_header(&[1, 2]), None);
    assert_eq!(header.extended(&[0x14]), None);
}

/// Each VOBS as its own domain's attributes say, the headers cut anywhere across packets and VOB files: nothing is
/// told, and the facts say what each is. Menus of another aspect ratio than the titles', 352 wide, 704 wide and MPEG-1
/// pictures are as a DVD has them.
#[test]
fn a_vobs_as_its_attributes_say_is_passed() {
    let dir = TempDir::new("vm-vobs-passed").unwrap();
    put(&dir, "VIDEO_TS.IFO", &ifo("VMG", of(PAL_169), [0; 2]));
    put(
        &dir,
        "VIDEO_TS.VOB",
        &packs(&group((720, 576), 3, 3, MPEG2, 1), 2000),
    );
    put(&dir, "VTS_01_0.IFO", &ifo("VTS", of(PAL_169), of(PAL_43)));
    put(
        &dir,
        "VTS_01_0.VOB",
        &packs(&group((720, 576), 3, 3, MPEG2, 1), 5),
    );
    let mut titles = Vec::new();
    for _ in 0..40 {
        titles.extend(group((720, 576), 2, 3, MPEG2, 12));
    }
    let all = packs(&titles, 13);
    let (first, second) = all.split_at(all.len() / 2048 / 2 * 2048);
    put(&dir, "VTS_01_1.VOB", first);
    put(&dir, "VTS_01_2.VOB", second);
    let ntsc = |resolution, mpeg1| attributes(Standard::Ntsc, false, resolution, mpeg1);
    for (set, size, resolution, coding) in [
        (2, (352, 480), Resolution::Half, MPEG2),
        (3, (704, 480), Resolution::Cropped, MPEG2),
        (4, (352, 240), Resolution::Quarter, MPEG2),
        (5, (352, 240), Resolution::Quarter, MPEG1),
    ] {
        put(
            &dir,
            &format!("VTS_0{set}_0.BUP"),
            &ifo(
                "VTS",
                ntsc(Resolution::Full, false),
                ntsc(resolution, !coding),
            ),
        );
        // (MPEG-1's aspect ratio code is of its pixels: 12, as of CCIR 601's 525 lines.)
        let aspect = if coding { 2 } else { 12 };
        put(
            &dir,
            &format!("VTS_0{set}_1.VOB"),
            &packs(&group(size, aspect, 4, coding, 3), 100),
        );
    }
    let (problems, facts) = checked(&dir);
    assert_eq!(problems, [], "{facts:#?}");
    assert_eq!(facts.len(), 7, "{facts:#?}");
    assert_eq!(
        facts[2],
        [
            "VIDEO_TS/VTS_01_1.VOB to VTS_01_2.VOB",
            "a title set's titles (VTS): VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x576 (PAL), 4:3",
            "480 pictures; sequence headers: 40",
            "MPEG-2, 720x576, aspect ratio code 2 (4:3), frame rate code 3 (25): 480 pictures",
        ]
    );
    assert_eq!(
        facts[0][1],
        "the disc's menus (VMGM): VIDEO_TS.IFO's VMGM_V_ATR says MPEG-2, 720x576 (PAL), 16:9"
    );
    assert_eq!(
        facts[1][1],
        "a title set's menus (VTSM): VTS_01_0.IFO's VTSM_V_ATR says MPEG-2, 720x576 (PAL), 16:9"
    );
    assert_eq!(
        facts[6][1],
        "a title set's titles (VTS): VTS_05_0.BUP's VTS_V_ATR says MPEG-1, 352x240 (NTSC), 4:3"
    );
    assert_eq!(
        facts[6][3],
        "MPEG-1, 352x240, frame rate code 4 (29.97): 3 pictures"
    );
}

/// What is not as the attributes say is told, each kind once with how often, where it comes after another: of the
/// title set's titles by theirs (VTS_V_ATR), of its menus by theirs.
#[test]
fn a_sequence_header_unlike_its_attributes_is_told() {
    let cases: [(&str, (u32, u32), u8, u8, bool, &[(Severity, &str)]); 7] = [
        (
            "16:9 in 4:3",
            (720, 576),
            3,
            3,
            MPEG2,
            &[(
                Severity::Error,
                "aspect ratio code 3 (16:9), frame rate code 3 (25); VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x576 (PAL), 4:3",
            )],
        ),
        (
            "HD",
            (1440, 1080),
            3,
            3,
            MPEG2,
            &[
                (
                    Severity::Error,
                    "MPEG-2, 1440x1080, aspect ratio code 3 (16:9), frame rate code 3 (25): not one of the picture sizes of a PAL DVD's video (720x576, 704x576, 352x576, 352x288); VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x576 (PAL), 4:3",
                ),
                (Severity::Error, "aspect ratio code 3 (16:9)"),
            ],
        ),
        (
            "half",
            (352, 576),
            2,
            3,
            MPEG2,
            &[(
                Severity::Warning,
                "MPEG-2, 352x576, aspect ratio code 2 (4:3), frame rate code 3 (25); VTS_01_0.IFO's VTS_V_ATR says MPEG-2, 720x576 (PAL), 4:3",
            )],
        ),
        (
            "rate",
            (720, 576),
            2,
            1,
            MPEG2,
            &[(
                Severity::Error,
                "frame rate code 1 (23.976): a PAL DVD's is 3 (25); VTS_01_0.IFO's",
            )],
        ),
        (
            "square",
            (720, 576),
            1,
            3,
            MPEG2,
            &[(
                Severity::Error,
                "aspect ratio code 1 (square pixels), frame rate code 3 (25): not one of a DVD's aspect ratios (2: 4:3, 3: 16:9)",
            )],
        ),
        (
            "MPEG-1",
            (352, 288),
            8,
            3,
            MPEG1,
            &[
                (
                    Severity::Error,
                    "MPEG-1, 352x288, frame rate code 3 (25); VTS_01_0.IFO's VTS_V_ATR says MPEG-2",
                ),
                (Severity::Warning, "MPEG-1, 352x288"),
            ],
        ),
        (
            "NTSC",
            (720, 480),
            2,
            4,
            MPEG2,
            &[
                (
                    Severity::Error,
                    "MPEG-2, 720x480, aspect ratio code 2 (4:3), frame rate code 4 (29.97): not one of the picture sizes of a PAL DVD's",
                ),
                (
                    Severity::Error,
                    "frame rate code 4 (29.97): a PAL DVD's is 3 (25)",
                ),
            ],
        ),
    ];
    for (name, size, aspect, rate, coding, wanted) in cases {
        let dir = TempDir::new("vm-vobs-told").unwrap();
        put(&dir, "VTS_01_0.IFO", &ifo("VTS", of(PAL_169), of(PAL_43)));
        // (The menus' 16:9 is as theirs say.)
        put(
            &dir,
            "VTS_01_0.VOB",
            &packs(&group((720, 576), 3, 3, MPEG2, 2), 700),
        );
        let mut titles = group((720, 576), 2, 3, MPEG2, 12);
        for _ in 0..2 {
            titles.extend(group(size, aspect, rate, coding, 1));
        }
        titles.extend(group((720, 576), 2, 3, MPEG2, 12));
        titles.extend(group(size, aspect, rate, coding, 1));
        titles.extend(group((720, 576), 2, 3, MPEG2, 12));
        put(&dir, "VTS_01_1.VOB", &packs(&titles, 50));
        let (problems, facts) = checked(&dir);
        let told: Vec<(Severity, &str)> = problems
            .iter()
            .filter(|(_, _, _, message)| !message.starts_with("the sequence header says"))
            .map(|(severity, file, object, message)| {
                assert_eq!(file, "VIDEO_TS/VTS_01_1.VOB", "{name}");
                assert!(
                    object.starts_with("picture 13 (sector "),
                    "{name}: {object}"
                );
                (*severity, message.as_str())
            })
            .collect();
        assert_eq!(told.len(), wanted.len(), "{name}: {problems:#?}");
        for ((severity, message), (wanted_severity, part)) in told.iter().zip(wanted) {
            assert_eq!(severity, wanted_severity, "{name}: {message}");
            assert!(message.contains(part), "{name}: {message}\n{part}");
            assert!(
                message.ends_with(" (2 like it in all)"),
                "{name}: {message}"
            );
        }
        // Where it changes, and back: a warning, four times.
        let changes: Vec<_> = (problems.iter())
            .filter(|(_, _, _, message)| message.starts_with("the sequence header says"))
            .collect();
        assert_eq!(changes.len(), 1, "{name}: {problems:#?}");
        let (severity, _, object, message) = changes[0];
        assert_eq!(
            (*severity, object.starts_with("picture 13 ")),
            (Severity::Warning, true),
            "{name}"
        );
        assert!(
            message.contains(
                "and the one before it (from picture 1) MPEG-2, 720x576, aspect ratio code 2 (4:3)"
            ),
            "{name}: {message}"
        );
        assert!(
            message.ends_with(" (4 like it in all)"),
            "{name}: {message}"
        );
        assert_eq!(facts[1][2], "39 pictures; sequence headers: 6", "{name}");
    }
}

/// Without attributes to go by (no IFO or BUP of the set that can be read), only where the headers change is told.
#[test]
fn without_attributes_the_changes_are_told() {
    let dir = TempDir::new("vm-vobs-unread").unwrap();
    put(&dir, "VTS_01_0.IFO", b"not an IFO");
    let mut titles = group((720, 576), 2, 3, MPEG2, 3);
    titles.extend(group((720, 576), 3, 3, MPEG2, 3));
    put(&dir, "VTS_01_1.VOB", &packs(&titles, 64));
    let (problems, facts) = checked(&dir);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0].0, Severity::Warning);
    assert_eq!(
        facts[0][1],
        "a title set's titles (VTS): VTS_01_0.IFO's VTS_V_ATR cannot be read"
    );
    // A pack that is not one, and PES packets cut short, are passed over.
    let mut broken = packs(&titles, 64);
    broken[2048..2052].copy_from_slice(&[1, 2, 3, 4]);
    broken[4096 + 19] = 0xFF;
    put(&dir, "VTS_01_1.VOB", &broken);
    let _ = checked(&dir);
}
