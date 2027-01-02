//! H.264 made by hand, right and then wrong in one thing, through the checks; and as a clip of a disc.

use super::avc::Avc;
use super::found::Found;
use super::mpeg2::Mpeg2;
use crate::verify::{Out, VerifyReport, verify_streams};
use disccraft_test_support::TempDir;

/// No problem.
const NONE: [String; 0] = [];
/// 27 MHz.
const PICTURE: i64 = 27_000_000 / 25;
/// A picture of 25 a second, 90 kHz.
const TICKS: i64 = 3_600;

#[derive(Default)]
struct Writer {
    bits: Vec<bool>,
}

impl Writer {
    fn put(&mut self, value: u32, count: u32) -> &mut Self {
        let bits = (0..count).rev().map(|at| value >> at & 1 == 1);
        self.bits.extend(bits);
        self
    }

    fn ue(&mut self, value: u32) -> &mut Self {
        let long = (value + 1).ilog2();
        self.put(0, long).put(value + 1, long + 1)
    }

    /// The bytes, the stop bit behind the bits.
    fn bytes(&mut self) -> Vec<u8> {
        self.put(1, 1);
        while !self.bits.len().is_multiple_of(8) {
            self.bits.push(false);
        }
        self.bits.chunks(8).map(byte).collect()
    }
}

fn byte(bits: &[bool]) -> u8 {
    bits.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit))
}

/// A NAL unit with its start code.
fn nal(header: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 1, header];
    let mut zeros = 0;
    for byte in payload {
        if zeros == 2 && *byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
        out.push(*byte);
    }
    out
}

/// What a stream says, and what it is.
#[derive(Clone)]
struct Stream {
    /// The rate (64 bit/s) and the buffer (16 bits).
    rate: u32,
    size: u32,
    constant: bool,
    /// The first delay and the sum of the two (90 kHz).
    delay: u32,
    sum: u32,
    slices: usize,
    delimiters: bool,
    /// Parameter sets and a buffering period at every IDR picture.
    sets: bool,
    periods: bool,
    pic_struct: u32,
    pictures: usize,
    /// The pictures from one IDR picture to the next.
    group: usize,
    /// How long after it is decoded a picture is shown (pictures), by its message and by its PES packet.
    shown: (u32, i64),
    /// The picture that is larger than the others, and its bytes.
    large: (usize, usize),
    /// The picture whose PES packet says half a picture more.
    late: Option<usize>,
    /// The picture that is not there.
    lost: Option<usize>,
    /// M6.1384: HRD parameters in its parameter set (and a buffering period and the delays in its messages), and the frames
    /// it says a decoder keeps (`max_dec_frame_buffering`; `None`: not said).
    hrd: bool,
    kept: Option<u32>,
    /// M6.1396: the access unit delimiter's byte, the set its buffering periods say, the messages before the parameter sets,
    /// and the clock's `fixed_frame_rate_flag`.
    delimiter: u8,
    period_set: u32,
    messages_first: bool,
    fixed: bool,
}

impl Default for Stream {
    fn default() -> Self {
        Self {
            // 4 Mbit/s and 4 Mbit.
            rate: 62_500,
            size: 250_000,
            constant: false,
            delay: 45_000,
            sum: 45_000,
            slices: 4,
            delimiters: true,
            sets: true,
            periods: true,
            pic_struct: 0,
            pictures: 30,
            group: 12,
            shown: (0, 0),
            large: (0, 60_000),
            late: None,
            lost: None,
            hrd: true,
            kept: None,
            delimiter: 0xF0,
            period_set: 0,
            messages_first: false,
            fixed: true,
        }
    }
}

impl Stream {
    fn sequence(&self) -> Vec<u8> {
        let mut w = Writer::default();
        // High at level 4.1; 4:2:0 of 8 bits; 8 bits of frame_num; the order of display is that of the coded pictures.
        w.put(100, 8).put(0, 8).put(41, 8).ue(0);
        w.ue(1).ue(0).ue(0).put(0, 2).ue(4).ue(2).ue(2).put(0, 1);
        // 120 macroblocks by 68, frames only, 8x8 direct, 8 lines cut.
        w.ue(119).ue(67).put(0b11, 2);
        w.put(1, 1).ue(0).ue(0).ue(0).ue(4);
        // The clock: 50 ticks a second, fixed.
        w.put(1, 1)
            .put(0, 4)
            .put(1, 1)
            .put(1, 32)
            .put(50, 32)
            .put(self.fixed.into(), 1);
        for _ in 0..2 {
            if !self.hrd {
                w.put(0, 1);
                continue;
            }
            w.put(1, 1).ue(0).put(0, 8);
            w.ue(self.rate - 1)
                .ue(self.size - 1)
                .put(self.constant.into(), 1);
            w.put(23, 5).put(17, 5).put(17, 5).put(0, 5);
        }
        // low_delay_hrd_flag, pic_struct_present_flag, and what a decoder keeps.
        if self.hrd {
            w.put(0, 1);
        }
        w.put(1, 1);
        match self.kept {
            Some(kept) => {
                // bitstream_restriction_flag, motion_vectors_over_pic_boundaries_flag, the bytes and bits a picture and a
                // macroblock may take, how far motion vectors reach, max_num_reorder_frames, max_dec_frame_buffering.
                w.put(1, 1).put(1, 1).ue(2).ue(1);
                w.ue(16).ue(16).ue(0).ue(kept);
            }
            None => {
                w.put(0, 1);
            }
        }
        nal(0x67, &w.bytes())
    }

    fn messages(&self, number: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let first = number.is_multiple_of(self.group);
        if first && self.periods && self.hrd {
            let mut w = Writer::default();
            w.ue(self.period_set);
            for _ in 0..2 {
                w.put(self.delay, 24).put(self.sum - self.delay, 24);
            }
            let message = w.bytes();
            out.extend([0, message.len() as u8]);
            out.extend(message);
        }
        let since = match number {
            0 => 0,
            _ if first => self.group,
            _ => number % self.group,
        };
        let mut w = Writer::default();
        if self.hrd {
            w.put(since as u32 * 2, 18).put(self.shown.0 * 2, 18);
        }
        let message = w.put(self.pic_struct, 4).bytes();
        out.extend([1, message.len() as u8]);
        out.extend(message);
        out.push(0x80);
        nal(0x06, &out)
    }

    /// Picture `number`: an IDR picture or a P picture, all of them to refer to.
    fn picture(&self, number: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let first = number.is_multiple_of(self.group);
        if self.delimiters {
            out.extend(nal(0x09, &[self.delimiter]));
        }
        if self.messages_first {
            out.extend(self.messages(number));
        }
        if first && self.sets {
            out.extend(self.sequence());
            let mut w = Writer::default();
            w.ue(0)
                .ue(0)
                .put(0, 2)
                .ue(0)
                .ue(0)
                .ue(0)
                .put(0, 3)
                .ue(0)
                .ue(0)
                .ue(0);
            out.extend(nal(0x68, &w.put(0, 3).bytes()));
        }
        if !self.messages_first {
            out.extend(self.messages(number));
        }
        let bytes = if number == self.large.0 {
            self.large.1
        } else {
            4_000
        };
        for slice in 0..self.slices {
            let mut w = Writer::default();
            w.ue(slice as u32 * 2_040)
                .ue(if first { 7 } else { 5 })
                .ue(0);
            w.put((number % self.group) as u32, 8);
            if first {
                w.ue(0).put(0, 2);
            } else {
                w.put(0, 3);
            }
            let mut data = w.bytes();
            data.resize(bytes / self.slices, 0xAA);
            out.extend(nal(if first { 0x65 } else { 0x41 }, &data));
        }
        out
    }

    /// Every picture's presentation and decoding time (90 kHz), and its bytes.
    fn units(&self) -> Vec<(i64, i64, Vec<u8>)> {
        let there = (0..self.pictures).filter(|number| Some(*number) != self.lost);
        there
            .map(|number| {
                let late = if Some(number) == self.late {
                    TICKS / 2
                } else {
                    0
                };
                let decoded = 90_000 + number as i64 * TICKS + late;
                (
                    decoded + self.shown.1 * TICKS,
                    decoded,
                    self.picture(number),
                )
            })
            .collect()
    }

    /// The errors (or all) of the stream, without the buffers of the packets.
    fn problems(&self) -> Vec<String> {
        let (mut avc, mut found) = (Avc::default(), Found::default());
        for (pts, dts, data) in self.units() {
            avc.take((pts, dts), &data, &mut found);
        }
        avc.check(&mut found);
        let mut out = Out::default();
        found.report("clip", &mut out);
        let problems = out.problems.iter();
        problems
            .map(|problem| format!("[{}] {}: {}", problem.kind, problem.object, problem.message))
            .collect()
    }
}

/// A picture of MPEG-2 that starts a closed group, its sequence header saying `rate` (400 bit/s) and 597 units of buffer, and
/// `bytes` of data behind its headers.
fn mpeg2_picture(rate: u32, ended: bool, bytes: usize) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0xB3];
    let mut w = Writer::default();
    w.put(1920, 12).put(1080, 12).put(3, 4).put(3, 4);
    w.put(rate, 18).put(1, 1).put(597, 10);
    out.extend(w.put(0, 3).bits.chunks(8).map(byte));
    // Main profile at high level, interlaced, 4:2:0, the group, the picture.
    out.extend([0, 0, 1, 0xB5, 0x14, 0x42, 0, 1, 0, 0]);
    out.extend([0, 0, 1, 0xB8, 0, 8, 0, 0x40]);
    out.extend([0, 0, 1, 0x00, 0, 0x0F, 0xFF, 0xF8]);
    out.extend([0, 0, 1, 1]);
    out.resize(out.len() + bytes, 0xAA);
    if ended {
        out.extend([0, 0, 1, 0xB7]);
    }
    out
}

#[test]
fn a_sequence_header_is_the_one_before_it_again() {
    let problems = |pictures: &[(u32, bool)]| {
        let (mut mpeg2, mut found) = (Mpeg2::default(), Found::default());
        for (number, (rate, ended)) in pictures.iter().enumerate() {
            let data = mpeg2_picture(*rate, *ended, 100_000);
            assert!(mpeg2.take(number as i64 * TICKS, &data, &mut found));
        }
        let lines = mpeg2.check(&mut found);
        let mut out = Out::default();
        found.report("clip", &mut out);
        let told = out.problems.iter();
        let told: Vec<String> = told
            .map(|problem| format!("{}: {}", problem.object, problem.message))
            .collect();
        (lines.join("\n"), told)
    };
    // 25 Mbit/s.
    let (said, told) = problems(&[(62_500, false); 3]);
    assert_eq!(told, NONE);
    for wanted in ["1920x1080", "says 25.0 Mbit/s", "sequence headers: 1"] {
        assert!(said.contains(wanted), "no {wanted} in {said}");
    }
    let (_, told) = problems(&[(62_500, false), (100_000, false), (100_000, false)]);
    let wanted = "picture 2 (0.04 s): another sequence header than before it (25.0 Mbit/s, then 40.0), and no end of sequence between them";
    assert_eq!(told, [wanted]);
    let (_, told) = problems(&[(62_500, true), (100_000, false)]);
    assert_eq!(told, NONE);
}

/// Asserts that a stream changed by `change` has a problem with each of `wanted` in it.
#[track_caller]
fn finds(wanted: &[&str], change: impl Fn(&mut Stream)) {
    let mut stream = Stream::default();
    change(&mut stream);
    let problems = stream.problems();
    for wanted in wanted {
        assert!(
            problems.iter().any(|problem| problem.contains(wanted)),
            "no {wanted} in {problems:#?}"
        );
    }
}

#[test]
fn a_stream_that_keeps_to_the_recommendation_has_no_problem() {
    assert_eq!(Stream::default().problems(), NONE);
}

#[test]
fn the_headers_at_the_pictures_are_checked() {
    finds(&["no access unit delimiter"], |stream| {
        stream.delimiters = false
    });
    finds(&["2 slices"], |stream| stream.slices = 2);
    finds(&["no buffering period starts at it"], |stream| {
        stream.periods = false
    });
    // A field's message on a frame; and a frame that is not there.
    finds(&["[timing]", "pic_struct Some(1)"], |stream| {
        stream.pic_struct = 1
    });
    finds(&["frame_num is 6, not the next one"], |stream| {
        stream.lost = Some(5)
    });
}

#[test]
fn parameter_sets_are_wanted_where_a_player_can_start() {
    let stream = Stream::default();
    let bare = Stream {
        sets: false,
        ..stream.clone()
    };
    let (mut avc, mut found) = (Avc::default(), Found::default());
    for number in 0..24 {
        let of = if number < 12 { &stream } else { &bare };
        let at = 90_000 + number as i64 * TICKS;
        let starts = avc.take((at, at), &of.picture(number), &mut found);
        assert_eq!(starts, number % 12 == 0);
    }
    avc.check(&mut found);
    let mut out = Out::default();
    found.report("clip", &mut out);
    assert_eq!(out.problems.len(), 1);
    let problem = &out.problems[0];
    assert_eq!(problem.object, "picture 13 (0.48 s)");
    assert!(problem.message.contains("no parameter sets"));
}

#[test]
fn the_buffer_the_stream_says_is_run() {
    // 320,000 bytes are 640 ms at 4 Mbit/s, and the first delay is 500 ms.
    finds(&["comes 140."], |stream| stream.large = (0, 320_000));
    // Filled all the time, a buffer of a second runs over soon after its first delay of a second; not when it is filled
    // only as fast as it has to be.
    finds(&["the buffer of 4000000 bits has to hold"], |stream| {
        (stream.constant, stream.delay, stream.sum) = (true, 90_000, 90_000);
        stream.pictures = 200;
    });
    let full = Stream {
        pictures: 200,
        delay: 90_000,
        sum: 90_000,
        ..Stream::default()
    };
    let problems = full.problems();
    assert!(
        problems
            .iter()
            .all(|problem| !problem.contains("has to hold")),
        "{problems:#?}"
    );
    finds(
        &["a first delay of 99000; the buffer fills in 90000"],
        |stream| {
            (stream.delay, stream.sum) = (99_000, 99_000);
        },
    );
    // 62,500 << 6 is 4 Mbit/s, and a Blu-ray has 40.
    finds(&["a Blu-ray has 40000000 and 30000000"], |stream| {
        stream.rate = 640_000;
    });
}

/// M6.1734: what an encoder's rounding makes of the times its messages say, a tick of the 90 kHz clock their first delays
/// are said in, is no error: the last bit of a picture that comes less than a tick after it is decoded, a first delay a tick
/// longer than the buffer fills in. More is, as before (each was an error).
#[test]
fn a_tick_of_rounding_is_no_error() {
    // The bits of the first picture when it is `large` bytes, against the 2,000,000 its first delay of half a second at 4
    // Mbit/s lets in: 4 bytes more (one a slice) are 8 µs later, and a tick is 11.1 µs. (One buffering period: the next
    // one's would come too soon after so large a picture.)
    let late = |large| Stream {
        large: (0, large),
        pictures: 12,
        ..Stream::default()
    };
    let bits = |large| {
        let stream = late(large);
        let (pts, dts, data) = stream.units().swap_remove(0);
        let mut avc = Avc::default();
        avc.take((pts, dts), &data, &mut Found::default());
        avc.coded.first().map_or(0, |coded| coded.picture.bits)
    };
    let over = (60_000..400_000)
        .step_by(4)
        .find(|large| bits(*large) > 2_000_000);
    let over = over.unwrap();
    assert_eq!(late(over - 4).problems(), NONE);
    assert_eq!(late(over).problems(), NONE, "less than 8 µs late");
    finds(&["the last of its", "comes 0.0"], |stream| {
        *stream = late(over + 12);
    });
    // The buffer of 4 Mbit fills in a second at 4 Mbit/s (90,000).
    let delay = |delay| {
        let problems = Stream {
            delay,
            sum: delay,
            ..Stream::default()
        }
        .problems();
        problems
            .into_iter()
            .filter(|problem| problem.contains("a first delay of"))
            .count()
    };
    assert_eq!((delay(90_000), delay(90_001), delay(90_002)), (0, 0, 1));
}

/// M6.1734: what a build asks of a stream's own messages before it keeps them ([`super::H264Messages`]) is what the disc's
/// check finds of the buffer and the times, the errors alone.
#[test]
fn a_build_hears_the_errors_of_the_buffer_and_the_times() {
    let errors = |stream: &Stream| {
        let mut messages = super::H264Messages::default();
        for (pts, dts, data) in stream.units() {
            messages.take((pts, dts), &data);
        }
        let errors = messages.errors().into_iter();
        errors.map(|problem| format!("[{}] {}: {}", problem.kind, problem.object, problem.message))
    };
    assert_eq!(errors(&Stream::default()).collect::<Vec<_>>(), NONE);
    for change in [
        (|stream: &mut Stream| stream.large = (0, 320_000)) as fn(&mut Stream),
        |stream| (stream.delay, stream.sum) = (99_000, 99_000),
        |stream| stream.late = Some(7),
        |stream| stream.shown = (0, 1),
    ] {
        let mut stream = Stream::default();
        change(&mut stream);
        // (The check finds more of some: how the pictures are shown, which is not of the buffer.)
        let told: Vec<String> = errors(&stream).collect();
        let found = stream.problems();
        assert!(!told.is_empty());
        assert!(
            told.iter().all(|told| found.contains(told)),
            "{told:#?} of {found:#?}"
        );
    }
}

/// M6.1172: two recordings one after another, each with the buffer its own parameter set says: 2 Mbit, which 4 Mbit/s fill in
/// 45,000, and twice that.
#[test]
fn each_picture_goes_by_its_own_buffer() {
    let problems = |first: &Stream, second: &Stream| {
        let (mut avc, mut found) = (Avc::default(), Found::default());
        for number in 0..24 {
            let of = if number < 12 { first } else { second };
            let at = 90_000 + number as i64 * TICKS;
            avc.take((at, at), &of.picture(number), &mut found);
        }
        avc.check(&mut found);
        let mut out = Out::default();
        found.report("clip", &mut out);
        let problems = out.problems.into_iter();
        problems.map(|problem| problem.message).collect::<Vec<_>>()
    };
    let small = Stream {
        size: 125_000,
        ..Stream::default()
    };
    let large = Stream {
        delay: 46_000,
        sum: 46_000,
        ..Stream::default()
    };
    // (M6.1773: where it changes, a warning.)
    assert_eq!(problems(&small, &large), [CHANGES_TO_4]);
    let wrong = Stream {
        size: 125_000,
        ..large.clone()
    };
    let told = problems(&small, &wrong);
    let wanted = "a first delay of 46000; the buffer fills in 45000";
    assert!(
        told.iter().any(|problem| problem.contains(wanted)),
        "{told:?}"
    );
}

/// M6.1773: the warning where the buffer 4 Mbit/s fill goes from 2 Mbit to 4.
const CHANGES_TO_4: &str = "its parameter set says 4.0 Mbit/s and a buffer of 4.0 Mbit, that of the picture before 4.0 Mbit/s and a buffer of 2.0 Mbit: H.264 lets the buffer change where the parameter set does (C.1.1), and it is counted so; whether a Blu-ray player does is not known";

/// M6.1773: 24 pictures, the first 12 of `first` and the others of `second`, each part from an IDR picture with its own
/// parameter sets: each picture's times (90 kHz) and bytes.
fn joined(first: &Stream, second: &Stream) -> Vec<(i64, i64, Vec<u8>)> {
    let units = (0..24).map(|number| {
        let of = if number < 12 { first } else { second };
        let at = 90_000 + number as i64 * TICKS;
        (at + of.shown.1 * TICKS, at, of.picture(number))
    });
    units.collect()
}

/// The problems (all of them) of `units` by their messages, without the buffers of the packets.
fn problems_of(units: &[(i64, i64, Vec<u8>)]) -> Vec<String> {
    let (mut avc, mut found) = (Avc::default(), Found::default());
    for (pts, dts, data) in units {
        avc.take((*pts, *dts), data, &mut found);
    }
    avc.check(&mut found);
    let mut out = Out::default();
    found.report("clip", &mut out);
    let problems = out.problems.iter();
    problems
        .map(|problem| format!("[{}] {}: {}", problem.kind, problem.object, problem.message))
        .collect()
}

/// 2 Mbit/s and a buffer of 2 Mbit, then 40 Mbit/s and 30 Mbit whose first picture is 400,000 bytes (recordings of their own
/// HRDs one after another).
fn slow_then_fast() -> (Stream, Stream) {
    let slow = Stream {
        rate: 31_250,
        size: 125_000,
        ..Stream::default()
    };
    let fast = Stream {
        large: (12, 400_000),
        ..of_a_disc()
    };
    (slow, fast)
}

/// M6.1773: where the parameter set says another buffer, the check counts on with it, as H.264 C.1.1 does: a larger buffer
/// from when the first bit of its first picture comes. It said that the 2 Mbit of the one before had to hold 3.6 Mbit
/// (with the 3.2 of the larger one's first picture, which came before the last of the other is decoded). A warning says
/// where it changes.
/// What is wrong still is (a first delay longer than the time from when the picture before it was in, C.3), and a build
/// that asks hears of the change (M6.1771: it writes one buffer then).
#[test]
fn the_buffer_goes_on_by_each_parameter_set() {
    let (slow, fast) = slow_then_fast();
    let changes = "[buffer] picture 13 (0.48 s): its parameter set says 40.0 Mbit/s and a buffer of 30.0 Mbit, that of the picture before 2.0 Mbit/s and a buffer of 2.0 Mbit: H.264 lets the buffer change where the parameter set does (C.1.1), and it is counted so; whether a Blu-ray player does is not known";
    assert_eq!(problems_of(&joined(&slow, &fast)), [changes]);
    // (The other way, it goes to the smaller one once the first picture is taken out; a first delay longer than the
    // 0.54 seconds since the last of the picture before it was in is an error, as it was.)
    let (slow, fast) = (
        Stream {
            large: (0, 60_000),
            ..slow
        },
        Stream {
            large: (0, 60_000),
            ..fast
        },
    );
    let back = [CHANGES_BACK];
    assert_eq!(problems_of(&joined(&fast, &slow)), back);
    let late = Stream {
        delay: 60_000,
        sum: 60_000,
        ..slow.clone()
    };
    let wanted = "a first delay of 60000, 48527.3 after the picture before it was in (NAL units)";
    let told = problems_of(&joined(&fast, &late));
    let said = format!("[buffer] picture 13 (0.48 s): {wanted}");
    assert!(
        told.iter().any(|problem| problem.starts_with(&said)),
        "{told:#?}"
    );
    let told = heard(&joined(&fast, &late));
    let error = |problem: &crate::Problem| {
        problem.severity == crate::Severity::Error && problem.message.starts_with(wanted)
    };
    assert!(told.iter().any(error), "{told:#?}");
    // (And a build hears of the change alone.)
    let told = heard(&joined(&slow, &fast));
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0]
            .message
            .starts_with("its parameter set says 40.0 Mbit/s")
    );
}

/// What a build hears of `units` ([`super::H264Messages::errors`]).
fn heard(units: &[(i64, i64, Vec<u8>)]) -> Vec<crate::Problem> {
    let mut messages = super::H264Messages::default();
    for (pts, dts, data) in units {
        messages.take((*pts, *dts), data);
    }
    messages.errors()
}

/// M6.1773: the warning where the buffer goes from 40 Mbit/s and 30 Mbit to 2 Mbit/s and 2 Mbit.
const CHANGES_BACK: &str = "[buffer] picture 13 (0.48 s): its parameter set says 2.0 Mbit/s and a buffer of 2.0 Mbit, that of the picture before 40.0 Mbit/s and a buffer of 30.0 Mbit: H.264 lets the buffer change where the parameter set does (C.1.1), and it is counted so; whether a Blu-ray player does is not known";

/// The problems of 36 pictures, the first and the last 12 of `outer` and those between of `inner`, each from an IDR picture
/// with its own parameter sets.
fn parts(outer: &Stream, inner: &Stream) -> Vec<String> {
    let (mut avc, mut found) = (Avc::default(), Found::default());
    for number in 0..36 {
        let of = if (12..24).contains(&number) {
            inner
        } else {
            outer
        };
        let at = 90_000 + number as i64 * TICKS;
        avc.take(
            (at + of.shown.1 * TICKS, at),
            &of.picture(number),
            &mut found,
        );
    }
    avc.check(&mut found);
    let mut out = Out::default();
    found.report("clip", &mut out);
    let problems = out.problems.into_iter();
    problems
        .filter(|problem| problem.severity.name() == "error")
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect()
}

/// M6.1384: a part between two that say their buffer says none (encoded beside recordings that go on as they are).
#[test]
fn the_buffer_is_said_all_through_or_nowhere() {
    let said = Stream::default();
    assert_eq!(parts(&said, &said), NONE);
    let silent = Stream {
        hrd: false,
        ..Stream::default()
    };
    assert_eq!(parts(&silent, &silent), NONE);
    let told = parts(&said, &silent);
    let wanted = "picture 13 (0.48 s): its parameter set does not say what buffer it needs, and that of the picture before does: the model of the buffer (H.264 C.1) cannot go on through the stream, as a Blu-ray's does (2 like it in all)";
    assert_eq!(told, [wanted]);
}

/// M6.1384: the frames a decoder keeps change at an IDR picture (as said, or as the level allows: 4 frames of 1080 lines at
/// level 4.1) while a picture before it waits to be shown; where none waits, nothing is lost.
#[test]
fn the_frames_a_decoder_keeps_stay_as_they_are() {
    let said = |kept, shown| Stream {
        kept,
        shown: (shown, i64::from(shown)),
        ..Stream::default()
    };
    assert_eq!(parts(&said(Some(4), 2), &said(None, 2)), NONE);
    let told = parts(&said(Some(4), 2), &said(Some(2), 2));
    let wanted = "picture 13 (0.48 s): max_dec_frame_buffering is 2 from it on, 4 before: a decoder that goes by H.264 Annex C drops the pictures it has not shown yet there (C.4.4; 1 not shown by their times) (2 like it in all)";
    assert_eq!(told, [wanted]);
    assert_eq!(parts(&said(Some(4), 0), &said(Some(2), 0)), NONE);
}

#[test]
fn a_picture_is_no_larger_and_no_sooner_than_its_level_allows() {
    // 384 bytes a macroblock, and half of them: of the first picture's own, and of as many as the level takes in the time
    // since the one before it.
    finds(&["1600004 bytes; the level allows 1568293"], |stream| {
        stream.large = (0, 1_600_000)
    });
    finds(&["1900004 bytes; the level allows 1889010"], |stream| {
        stream.large = (3, 1_900_000)
    });
    // Two fields and the frame behind them: the second field takes half as long as a frame.
    let mut avc = Avc::default();
    for (pts, dts, data) in Stream::default().units() {
        avc.take((pts, dts), &data, &mut Found::default());
    }
    let sizes = |avc: &Avc| {
        let (mut found, mut out) = (Found::default(), Out::default());
        let _ = avc.check_sizes(&mut found);
        found.report("clip", &mut out);
        out.problems
    };
    for number in 3..5 {
        avc.coded[number].picture.header.field = Some(number == 4);
    }
    (avc.coded[4].number, avc.coded[4].dts) = (1, avc.coded[3].dts);
    for coded in &mut avc.coded[5..] {
        coded.dts -= TICKS;
    }
    assert_eq!(sizes(&avc), []);
    // Behind a frame so soon is too soon.
    for coded in &mut avc.coded[8..] {
        coded.dts -= TICKS / 2;
    }
    let problems = sizes(&avc);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].object, "picture 9 (0.26 s)");
    assert!(
        problems[0]
            .message
            .contains("for which the level takes 33.20 ms")
    );
}

#[test]
fn a_player_can_start_often_enough() {
    // 28 pictures of 25 a second; that is all right at 4 Mbit/s, and 60 are not.
    finds(
        &["1.120 s to the next picture a player can start at; a Blu-ray has 1 "],
        |stream| {
            (stream.rate, stream.size) = (625_000, 1_875_000);
            (stream.group, stream.pictures) = (28, 60);
        },
    );
    let slow = Stream {
        group: 28,
        pictures: 60,
        ..Stream::default()
    };
    assert_eq!(slow.problems(), NONE);
    finds(&["2.400 s to the next picture"], |stream| {
        (stream.group, stream.pictures) = (60, 130);
    });
}

#[test]
fn the_times_of_the_messages_are_the_packets() {
    finds(&["it decoded -20.00 ms from"], |stream| {
        stream.late = Some(7)
    });
    finds(&["it shown -40.00 ms from"], |stream| stream.shown = (0, 1));
}

/// M6.1396 (GitHub issue #73): what the access unit delimiter says of the slices, the set of the buffering period and where
/// it comes, the delays of a decoder that keeps no frame, and a parameter set that changes where no sequence starts.
#[test]
fn the_messages_and_the_delimiters_agree_with_the_pictures() {
    finds(
        &["primary_pic_type 0 (I), but it has P slices (27 like it in all)"],
        |stream| stream.delimiter = 0x10,
    );
    // I, P and B.
    let any = Stream {
        delimiter: 0x50,
        ..Stream::default()
    };
    assert_eq!(any.problems(), NONE);
    finds(
        &["its buffering period says seq_parameter_set_id 1, and its slices go by 0"],
        |stream| stream.period_set = 1,
    );
    finds(
        &["a sequence parameter set comes after the SEI with its buffering period"],
        |stream| stream.messages_first = true,
    );
    finds(
        &["max_dec_frame_buffering is 0, but its dpb_output_delay is not"],
        |stream| (stream.kept, stream.shown) = (Some(0), (1, 1)),
    );
    // A P picture that brings a set of its own.
    let stream = Stream::default();
    let other = Stream {
        kept: Some(4),
        ..Stream::default()
    };
    let (mut avc, mut found) = (Avc::default(), Found::default());
    for number in 0..12 {
        let mut data = stream.picture(number);
        if number == 5 {
            data.splice(6..6, other.sequence());
        }
        let at = 90_000 + number as i64 * TICKS;
        avc.take((at, at), &data, &mut found);
    }
    avc.check(&mut found);
    let mut out = Out::default();
    found.report("clip", &mut out);
    let told: Vec<String> = (out.problems.iter())
        .map(|problem| format!("{}: {}", problem.object, problem.message))
        .collect();
    let wanted = "picture 6 (0.20 s): its sequence parameter set is not the one of the picture before it, and it is not an IDR picture: a coded video sequence keeps its set (7.4.1.2.1)";
    assert!(told.iter().any(|told| told == wanted), "{told:#?}");
}

/// M6.1396 (GitHub issue #73): the pictures of a sequence are all shown before those of the next one, and as far apart as a
/// fixed rate says.
#[test]
fn the_pictures_are_shown_in_their_sequences_and_at_their_rate() {
    let later = Stream {
        shown: (2, 2),
        kept: Some(4),
        ..Stream::default()
    };
    let sooner = Stream {
        kept: Some(4),
        ..Stream::default()
    };
    let told = parts(&later, &sooner);
    let wanted = "picture 12 (0.44 s): it is shown at 0.520 s, after a picture of the coded video sequence that follows its own (an IDR picture and those after it)";
    assert!(
        told.iter().any(|told| told.starts_with(wanted)),
        "{told:#?}"
    );
    assert_eq!(parts(&later, &later), NONE);
    finds(
        &[
            "picture 7 (0.24 s): the next picture is shown 60.00 ms after it, and fixed_frame_rate_flag says 40.00 (2 ticks)",
        ],
        |stream| stream.late = Some(7),
    );
    // Without the flag, nothing says how far apart they are.
    let free = Stream {
        late: Some(7),
        fixed: false,
        ..Stream::default()
    };
    let problems = free.problems();
    assert!(
        problems
            .iter()
            .all(|problem| !problem.contains("fixed_frame_rate_flag")),
        "{problems:#?}"
    );
    // A frame said to be shown for three fields, though the next one is shown two later.
    finds(
        &[
            "the next picture is shown 40.00 ms after it, and fixed_frame_rate_flag says 60.00 (3 ticks)",
        ],
        |stream| stream.pic_struct = 5,
    );
}

#[test]
fn a_decoder_keeps_no_more_than_the_level_has() {
    // Four frames of 1920x1080 at level 4.1.
    finds(
        &["a decoder keeps 5 pictures; the stream says 4"],
        |stream| {
            stream.shown = (10, 10);
        },
    );
}

/// A clip on its way to a file: packets that arrive one after another.
struct Clip {
    data: Vec<u8>,
    now: i64,
    /// The packet rate (27 MHz from one to the next).
    apart: i64,
    /// The clock when the first packet arrives.
    clock: i64,
}

impl Clip {
    /// A packet of `pid` with as much of `payload` as it holds; how much that was.
    fn packet(&mut self, pid: u16, begins: bool, clock: bool, payload: &[u8]) -> usize {
        let mut field = Vec::new();
        if clock {
            let now = self.clock + self.now;
            let bits = (now / 300) << 15 | 0x7E00 | (now % 300);
            field.push(0x10);
            field.extend_from_slice(&bits.to_be_bytes()[2..]);
        }
        let room = 184 - if clock { field.len() + 1 } else { 0 };
        let take = payload.len().min(room);
        let stuffed = clock || take < room;
        let mut packet = vec![0x47, u8::from(begins) << 6 | (pid >> 8) as u8, pid as u8];
        packet.push(u8::from(stuffed) << 5 | u8::from(take > 0) << 4);
        if stuffed {
            let length = 183 - take;
            if field.is_empty() && length > 0 {
                field.push(0);
            }
            field.resize(length, 0xFF);
            packet.push(length as u8);
            packet.extend(field);
        }
        packet.extend_from_slice(&payload[..take]);
        assert_eq!(packet.len(), 188);
        self.data
            .extend_from_slice(&(self.now as u32).to_be_bytes());
        self.data.extend(packet);
        self.now += self.apart;
        take
    }

    /// The clip of `stream`, each picture's packets `ahead` (27 MHz) before it is decoded at the earliest.
    fn new(stream: &Stream, apart: i64, ahead: i64) -> Self {
        Self::of(stream.units(), &|_| apart, ahead)
    }

    /// The clip of `units`, the packets of each (by its number) `apart`.
    fn of(units: Vec<(i64, i64, Vec<u8>)>, apart: &dyn Fn(usize) -> i64, ahead: i64) -> Self {
        let mut clip = Self {
            data: Vec::new(),
            now: 0,
            apart: apart(0),
            clock: units[0].1 * 300 - ahead,
        };
        // A pointer, and a program map with the video alone.
        let mut map = vec![0, 2, 0xB0, 18, 0, 1, 0xC1, 0, 0, 0xF0, 0x01, 0xF0, 0];
        map.extend([0x1B, 0xF0, 0x11, 0xF0, 0, 0, 0, 0, 0]);
        clip.packet(0x100, true, false, &map);
        let mut clocked = -PICTURE;
        for (number, (pts, dts, data)) in units.into_iter().enumerate() {
            clip.apart = apart(number);
            clip.now = clip.now.max(dts * 300 - ahead - clip.clock);
            let time = |mark: u8, time: i64| {
                [
                    mark << 4 | (time >> 29 & 0x0E) as u8 | 1,
                    (time >> 22) as u8,
                    (time >> 14) as u8 | 1,
                    (time >> 7) as u8,
                    (time << 1) as u8 | 1,
                ]
            };
            let mut packet = vec![0, 0, 1, 0xE0, 0, 0, 0x80, 0xC0, 10];
            packet.extend(time(3, pts));
            packet.extend(time(1, dts));
            packet.extend(data);
            let (mut rest, mut begins) = (&packet[..], true);
            while !rest.is_empty() {
                if clip.now >= clocked + PICTURE {
                    clocked = clip.now;
                    clip.packet(0x1001, false, true, &[]);
                }
                let took = clip.packet(0x1011, begins, false, rest);
                (rest, begins) = (&rest[took..], false);
            }
        }
        clip
    }

    /// The report of a disc with this clip and nothing else.
    fn report(&self) -> VerifyReport {
        let dir = TempDir::new("verify-streams").unwrap();
        let folder = dir.join("BDMV/STREAM");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("00001.m2ts"), &self.data).unwrap();
        // (What makes a folder a Blu-ray's.)
        std::fs::write(dir.join("BDMV/index.bdmv"), b"INDX0200").unwrap();
        verify_streams(dir.path())
    }

    /// The problems of the clip, without those of the rest of the disc.
    fn problems(&self) -> Vec<String> {
        let report = self.report();
        assert_eq!(report.streams.len(), 1);
        let own = report.problems.iter();
        own.filter(|problem| problem.file.contains("m2ts"))
            .map(|problem| format!("[{}] {}: {}", problem.kind, problem.object, problem.message))
            .collect()
    }
}

/// 40 Mbit/s of packets.
const FAST: i64 = 1_015;
const SECOND: i64 = 27_000_000;

/// As [`Stream::default`], with the rate and the buffer of a Blu-ray.
fn of_a_disc() -> Stream {
    Stream {
        rate: 625_000,
        size: 1_875_000,
        ..Stream::default()
    }
}

#[test]
fn a_clip_whose_packets_come_in_time_has_no_problem() {
    let clip = Clip::new(&of_a_disc(), FAST, SECOND / 2);
    assert_eq!(clip.problems(), NONE);
    let report = clip.report();
    let facts = &report.streams[0];
    assert_eq!(facts.file, "BDMV/STREAM/00001.m2ts");
    let said = facts.lines.join("\n");
    for wanted in [
        "H.264 profile 100 level 4.1, 1920x1080, 25.000 a second, frames only",
        "30 frames, 0 as two fields; 3 to start at (0 open), 0.480 s apart at the most; 4 to 4 slices",
        "says 40.0 Mbit/s and a buffer of 30.0 Mbit",
        "the largest picture for its time is picture 1 (0.00 s) with ",
    ] {
        assert!(said.contains(wanted), "no {wanted} in {said}");
    }
}

#[test]
fn packets_that_come_too_late_are_found() {
    // 60,000 bytes take 12 ms at 40 Mbit/s.
    let problems = Clip::new(&of_a_disc(), FAST, SECOND / 200).problems();
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("picture packet 1: not all in the buffer")),
        "{problems:#?}"
    );
}

#[test]
fn packets_that_come_faster_than_the_stream_says_fill_the_transport_buffer() {
    // 40 Mbit/s of packets of a stream that says 4.
    let problems = Clip::new(&Stream::default(), FAST, SECOND / 2).problems();
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("bytes in the transport buffer of 512")),
        "{problems:#?}"
    );
}

/// The problems of a disc whose clip DiscCraft's multiplexer made of `stream`, without those of the rest of the disc.
fn multiplexed(stream: &Stream) -> Vec<String> {
    let units = stream.units().into_iter().enumerate();
    let units = units.map(|(number, (pts, dts, data))| disccraft_m2tsmux::EsUnit {
        pts: u64::try_from(pts).unwrap(),
        dts: u64::try_from(dts).unwrap(),
        data,
        random_access: number.is_multiple_of(stream.group),
    });
    let video = disccraft_m2tsmux::EsInput {
        pid: disccraft_m2tsmux::VIDEO_PID,
        kind: disccraft_m2tsmux::StreamKind::H264Video,
        units: units.collect(),
    };
    let mut data = Vec::new();
    let config = disccraft_m2tsmux::MuxConfig::default();
    let layout = disccraft_m2tsmux::mux_m2ts(&[video], &config, &mut data).unwrap();
    assert_eq!(layout.late_packets, 0);
    let clip = Clip {
        data,
        now: 0,
        apart: 0,
        clock: 0,
    };
    clip.problems()
}

/// M6.1767: the multiplexer sends H.264 that says 4 Mbit/s no faster than its transport buffer empties (4.8 Mbit/s), as the
/// check counts it: the buffer never holds more than its 512 bytes. (The packets came at the stream's 48 Mbit/s, and
/// filled it.) H.264 that says less than it takes (64 kbit/s) is sent as before, and the check says so.
#[test]
fn what_the_multiplexer_sends_keeps_to_the_transport_buffer() {
    let problems = multiplexed(&of_a_disc_saying(62_500));
    let over = |problems: &[String]| {
        let mut problems = problems.iter();
        problems.any(|problem| problem.contains("bytes in the transport buffer of 512"))
    };
    assert!(!over(&problems), "{problems:#?}");
    let problems = multiplexed(&of_a_disc_saying(1_000));
    assert!(over(&problems), "{problems:#?}");
}

/// M6.1773: the packets of a clip whose parameter set goes from 2 Mbit/s to 40 (and its buffer from 2 Mbit to 30), sent no
/// faster than each part's transport buffer empties (1.2 times its rate: 2.0 Mbit/s of packets, then 40), go through the
/// buffers of each from the first packet of its first picture on (H.222.0 2.14.3.1 by the HRD parameters, as C.1.1 changes
/// them). The check went by the first part's all through: it found the transport buffer full, and the large first picture
/// of the second part late in a buffer of 2 Mbit. The other way, the second part is sent as slow, and only then.
#[test]
fn the_packets_go_through_the_buffers_of_each_parameter_set() {
    let (slow, fast) = slow_then_fast();
    let apart = |number: usize| if number < 12 { 20_000 } else { FAST };
    let clip = Clip::of(joined(&slow, &fast), &apart, SECOND / 2);
    let changes = "[buffer] picture 13 (0.48 s): its parameter set says 40.0 Mbit/s";
    let problems = clip.problems();
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].starts_with(changes), "{problems:#?}");
    let said = clip.report().streams[0].lines.join("\n");
    assert!(said.contains(" of 30.0 Mbit at the most"), "{said}");
    let (slow, fast) = (
        Stream {
            large: (0, 60_000),
            ..slow
        },
        Stream {
            large: (0, 60_000),
            ..fast
        },
    );
    let back = |number: usize| if number < 12 { FAST } else { 20_000 };
    let clip = Clip::of(joined(&fast, &slow), &back, SECOND / 2);
    assert_eq!(clip.problems(), [CHANGES_BACK]);
    // (The second part as fast as the first: its transport buffer is full.)
    let clip = Clip::of(joined(&fast, &slow), &|_| FAST, SECOND / 2);
    let problems = clip.problems();
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("bytes in the transport buffer of 512")),
        "{problems:#?}"
    );
}

/// [`Stream::default`] at `rate` (64 bit/s).
fn of_a_disc_saying(rate: u32) -> Stream {
    Stream {
        rate,
        ..Stream::default()
    }
}

#[test]
fn a_clock_that_stands_still_too_long_is_found() {
    // Pictures of 5 a second to send: the clock comes with a picture.
    let mut clip = Clip::new(&of_a_disc(), FAST, SECOND / 2);
    // Half a second more from the 900th packet on, in the arrival times alone.
    for packet in clip.data.chunks_mut(192).skip(900) {
        let stamp = u32::from_be_bytes([packet[0], packet[1], packet[2], packet[3]]);
        packet[..4].copy_from_slice(&(stamp + 13_500_000).to_be_bytes());
    }
    let problems = clip.problems();
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("PCR: 500.0000 ms from the arrival times")),
        "{problems:#?}"
    );
}
