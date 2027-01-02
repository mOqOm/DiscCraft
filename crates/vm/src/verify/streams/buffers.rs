//! The buffers a player's decoder takes the video through, as the packets of a clip arrive (ITU-T H.222.0 2.4.2.4 and, for
//! H.264, 2.14.3.1): the transport buffer, the multiplexing buffer and the elementary stream buffer, from which a picture
//! is taken at its decoding time, all of it there.

use std::collections::VecDeque;

/// Ticks a second.
pub(super) const CLOCK: i64 = 27_000_000;

/// How large the buffers are and how fast they empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Sizes {
    /// Out of the transport buffer (bit/s).
    pub(super) transport_rate: i64,
    /// Into the elementary stream buffer (bit/s).
    pub(super) rate: i64,
    /// Bits.
    pub(super) multiplex: i64,
    pub(super) elementary: i64,
}

/// What came of a clip.
#[derive(Debug, Clone, Default)]
pub(super) struct Outcome {
    /// The most the transport buffer held (bits), and how many packets were too much for it.
    pub(super) transport_most: i64,
    pub(super) transport_over: Vec<i64>,
    /// The most the two other buffers held together, and how much they were over at the most (bits; when, and how large
    /// the elementary stream and the multiplexing buffer were then: M6.1773).
    pub(super) most: i64,
    pub(super) over: Option<(i64, i64)>,
    pub(super) over_of: (i64, i64),
    pub(super) overs: usize,
    /// M6.1773: the largest the elementary stream buffer was (bits).
    pub(super) elementary: i64,
    /// How long (27 MHz) before it is decoded the last of a picture was in: the least, and that picture's number.
    pub(super) spare: Option<(i64, usize)>,
    /// The pictures that were not all in: their numbers.
    pub(super) late: Vec<usize>,
    /// The longest (27 MHz) that a picture's first bits waited.
    pub(super) longest: i64,
}

struct Waiting {
    number: usize,
    /// When it is decoded (27 MHz).
    at: i64,
    bits: i64,
}

/// The buffers at a time. Bits are counted in parts of which a second's ticks make a bit, so that rates are whole.
pub(super) struct Buffers {
    sizes: Sizes,
    /// M6.1773: the sizes of the parameter set of the pictures that come now ([`Buffers::change`]), and a smaller elementary
    /// stream buffer they take after the picture decoded at a time (27 MHz).
    said: Sizes,
    smaller: Option<(i64, Sizes)>,
    now: i64,
    /// When the transport buffer is empty if nothing more comes.
    transport_empty: i64,
    multiplex: i64,
    elementary: i64,
    waiting: VecDeque<Waiting>,
    /// The picture that comes in.
    coming: Option<Waiting>,
    pub(super) outcome: Outcome,
}

impl Buffers {
    pub(super) fn new(sizes: Sizes) -> Self {
        Self {
            sizes,
            said: sizes,
            smaller: None,
            now: i64::MIN,
            transport_empty: i64::MIN,
            multiplex: 0,
            elementary: 0,
            waiting: VecDeque::new(),
            coming: None,
            outcome: Outcome {
                elementary: sizes.elementary,
                ..Outcome::default()
            },
        }
    }

    /// The sizes of the parameter set of the pictures that come now.
    pub(super) fn said(&self) -> Sizes {
        self.said
    }

    /// M6.1773: the buffers of another parameter set, whose first picture (decoded at `decoded`, 27 MHz) comes with the
    /// next packet. Where the active parameter set changes, the rate its HRD parameters say takes effect as the first bits
    /// of that picture come, and so does a larger buffer; a smaller one once the picture is decoded (ITU-T H.264 C.1.1).
    /// H.222.0 2.14.3.1 says the rate out of the transport buffer and the size of the elementary stream buffer (and so of
    /// the multiplexing buffer) by them.
    pub(super) fn change(&mut self, sizes: Sizes, decoded: i64) {
        self.said = sizes;
        self.sizes.transport_rate = sizes.transport_rate;
        self.sizes.rate = sizes.rate;
        if sizes.elementary >= self.sizes.elementary {
            self.sizes = sizes;
            self.smaller = None;
        } else {
            self.smaller = Some((decoded, sizes));
        }
        self.outcome.elementary = self.outcome.elementary.max(sizes.elementary);
    }

    /// A picture that is decoded at `decoded` starts with the next packet, which arrives at `now`.
    pub(super) fn begin(&mut self, number: usize, now: i64, decoded: i64) {
        self.finish();
        self.outcome.longest = self.outcome.longest.max(decoded.saturating_sub(now));
        self.coming = Some(Waiting {
            number,
            at: decoded,
            bits: 0,
        });
    }

    /// The picture that came in is whole.
    pub(super) fn finish(&mut self) {
        let Some(whole) = self.coming.take() else {
            return;
        };
        // What is before it in the multiplexing buffer goes on first.
        let last = self.now + div_ceil(self.multiplex, self.sizes.rate);
        let spare = whole.at.saturating_sub(last);
        if self.outcome.spare.is_none_or(|(least, _)| spare < least) {
            self.outcome.spare = Some((spare, whole.number));
        }
        self.waiting.push_back(whole);
    }

    /// A packet arrives at `now` with `payload` bytes of the stream.
    pub(super) fn packet(&mut self, now: i64, payload: usize) {
        // All of a packet is in the transport buffer, and its last byte leaves it at the end. (M6.1767: as the multiplexer
        // counts it.)
        let rate = u64::try_from(self.sizes.transport_rate).unwrap_or(0);
        let left = u64::try_from(self.transport_empty.saturating_sub(now)).unwrap_or(0);
        let held = disccraft_m2tsmux::transport_held(left, rate);
        self.outcome.transport_most = self
            .outcome
            .transport_most
            .max(i64::try_from(held).unwrap_or(i64::MAX));
        if disccraft_m2tsmux::transport_over(held) {
            self.outcome.transport_over.push(now);
        }
        let takes = disccraft_m2tsmux::transport_packet_ticks(rate).unwrap_or(u64::MAX);
        let takes = i64::try_from(takes).unwrap_or(i64::MAX);
        self.transport_empty = self.transport_empty.max(now).saturating_add(takes);
        self.go_to(self.transport_empty);
        let bits = i64::try_from(payload).unwrap_or(0) * 8;
        if let Some(coming) = self.coming.as_mut() {
            coming.bits += bits;
        }
        self.multiplex += bits * CLOCK;
        self.measure();
    }

    /// All has arrived: the pictures that are left are taken out.
    pub(super) fn end(mut self) -> Outcome {
        self.finish();
        self.go_to(i64::MAX);
        self.outcome
    }

    fn measure(&mut self) {
        let held = (self.multiplex + self.elementary) / CLOCK;
        self.outcome.most = self.outcome.most.max(held);
        let over = held - self.sizes.elementary - self.sizes.multiplex;
        if over > 0 {
            self.outcome.overs += 1;
            if self.outcome.over.is_none_or(|(most, _)| over > most) {
                self.outcome.over = Some((over, self.now));
                self.outcome.over_of = (self.sizes.elementary, self.sizes.multiplex);
            }
        }
    }

    fn go_to(&mut self, now: i64) {
        while let Some(next) = self.waiting.pop_front_if(|next| next.at <= now) {
            self.fill(next.at);
            let bits = next.bits * CLOCK;
            let missing = bits - self.elementary;
            if missing > 0 {
                self.outcome.late.push(next.number);
                self.elementary = 0;
                self.multiplex = (self.multiplex - missing).max(0);
            } else {
                self.elementary -= bits;
            }
            if let Some((at, sizes)) = self.smaller
                && next.at >= at
            {
                self.sizes = sizes;
                self.smaller = None;
            }
        }
        if now < i64::MAX {
            self.fill(now);
        }
    }

    fn fill(&mut self, now: i64) {
        let passed = now.saturating_sub(self.now).max(0);
        let room = (self.sizes.elementary * CLOCK - self.elementary).max(0);
        let moved = passed
            .saturating_mul(self.sizes.rate)
            .min(room)
            .min(self.multiplex);
        self.multiplex -= moved;
        self.elementary += moved;
        self.now = self.now.max(now);
    }
}

fn div_ceil(value: i64, by: i64) -> i64 {
    if by <= 0 {
        return 0;
    }
    value / by + i64::from(value % by > 0)
}

#[cfg(test)]
mod tests {
    use super::{Buffers, CLOCK, Outcome, Sizes};

    const SIZES: Sizes = Sizes {
        transport_rate: 48_000_000,
        rate: 40_000_000,
        multiplex: 100_000,
        elementary: 1_000_000,
    };
    /// A packet at 47 Mbit/s.
    const APART: i64 = 864;

    /// `pictures` (packets, and when they are decoded in milliseconds), the packets one after another.
    fn run(pictures: &[(i64, i64)]) -> Outcome {
        let mut buffers = Buffers::new(SIZES);
        let mut now = 0;
        for (number, (packets, decoded)) in pictures.iter().enumerate() {
            buffers.begin(number, now, decoded * CLOCK / 1000);
            for _ in 0..*packets {
                buffers.packet(now, 184);
                now += APART;
            }
        }
        buffers.end()
    }

    #[test]
    fn pictures_that_are_in_by_their_time_pass() {
        // 500 packets are 736,000 bits: 18.4 ms at 40 Mbit/s.
        let outcome = run(&[(500, 20), (300, 40)]);
        assert!(outcome.late.is_empty(), "{outcome:?}");
        assert!(outcome.over.is_none() && outcome.transport_over.is_empty());
        let (spare, number) = outcome.spare.unwrap();
        assert_eq!(number, 0);
        assert!((1_400 * 27..1_700 * 27).contains(&spare), "{spare}");
    }

    #[test]
    fn a_picture_that_is_not_all_in_is_late() {
        let outcome = run(&[(500, 18), (300, 40)]);
        assert_eq!(outcome.late, [0]);
        assert!(outcome.spare.unwrap().0 < 0);
    }

    #[test]
    fn more_than_the_buffers_hold_is_over() {
        let outcome = run(&[(400, 100), (400, 110)]);
        assert!(outcome.late.is_empty());
        let (over, _) = outcome.over.unwrap();
        assert_eq!(over, 800 * 184 * 8 - 1_100_000);
        // At 40 Mbit/s out of the transport buffer, 47 in: over after 2 packets and some more.
        let slow = Sizes {
            transport_rate: 24_000_000,
            ..SIZES
        };
        let mut buffers = Buffers::new(slow);
        buffers.begin(0, 0, CLOCK);
        for number in 0..6 {
            buffers.packet(number * APART, 184);
        }
        let outcome = buffers.end();
        assert_eq!(outcome.transport_over, [4 * APART, 5 * APART]);
    }

    /// M6.1773: where the stream's parameter set changes, the transport buffer empties at its rate from the first packet of
    /// its first picture on, and the elementary stream buffer is its size.
    #[test]
    fn another_parameter_set_empties_at_its_own_rate() {
        let slow = Sizes {
            transport_rate: 9_600_000,
            elementary: 500_000,
            ..SIZES
        };
        let mut buffers = Buffers::new(slow);
        // (A packet every 160 us, 9.4 Mbit/s, then at 47 Mbit/s.)
        let mut now = 0;
        buffers.begin(0, now, CLOCK);
        for _ in 0..10 {
            buffers.packet(now, 184);
            now += 4_320;
        }
        buffers.change(SIZES, 2 * CLOCK);
        assert_eq!(buffers.said(), SIZES);
        buffers.begin(1, now, 2 * CLOCK);
        for _ in 0..500 {
            buffers.packet(now, 184);
            now += APART;
        }
        let outcome = buffers.end();
        assert!(outcome.transport_over.is_empty(), "{outcome:?}");
        assert!(outcome.late.is_empty() && outcome.over.is_none());
        assert_eq!(outcome.elementary, SIZES.elementary);
        // (All at the first one's rate: over from the 11th packet on.)
        let mut buffers = Buffers::new(slow);
        buffers.begin(0, 0, CLOCK);
        for number in 0..20 {
            buffers.packet(number * APART, 184);
        }
        assert!(!buffers.end().transport_over.is_empty());
    }

    /// M6.1773: a smaller elementary stream buffer is taken once the first picture of its parameter set is decoded: what
    /// came before fits in the larger one till then, and a picture that comes after does not.
    #[test]
    fn a_smaller_buffer_is_taken_once_its_first_picture_is_decoded() {
        let smaller = Sizes {
            elementary: 100_000,
            ..SIZES
        };
        let mut buffers = Buffers::new(SIZES);
        // (736,000 bits, then 73,600 of the smaller one's first picture, then 147,200 after it is decoded.)
        buffers.begin(0, 0, CLOCK / 10);
        for number in 0..500 {
            buffers.packet(number * APART, 184);
        }
        buffers.change(smaller, CLOCK / 5);
        assert_eq!(buffers.said(), smaller);
        buffers.begin(1, 500 * APART, CLOCK / 5);
        for number in 500..550 {
            buffers.packet(number * APART, 184);
        }
        let later = CLOCK / 4;
        buffers.begin(2, later, CLOCK * 3 / 10);
        for number in 0..100 {
            buffers.packet(later + number * APART, 184);
        }
        let outcome = buffers.end();
        assert!(outcome.over.is_none(), "{outcome:?}");
        assert_eq!(outcome.late, [2]);
        assert_eq!(outcome.elementary, SIZES.elementary);
    }
}
