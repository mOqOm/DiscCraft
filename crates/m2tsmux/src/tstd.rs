//! M6.1767: how fast the transport buffer of a player's decoder empties of H.264 video (ITU-T H.222.0 (06/2021) 2.14.3.1),
//! from what the video's sequence parameter set says: the multiplexer sends the video no faster than that (when it is in
//! time so), and the check of a disc's streams reads a clip by the same.

/// Ticks a second (27 MHz).
const CLOCK: u64 = 27_000_000;
/// What a transport buffer holds (2.4.2.4), and a transport packet, in bits.
const TRANSPORT_BUFFER_BITS: u64 = 512 * 8;
const TRANSPORT_PACKET_BITS: u64 = 188 * 8;
/// The most bytes of a sequence parameter set that are read (after its header, without emulation prevention).
const SPS_BYTES: usize = 1_024;
/// `cpb_cnt_minus1` is at most 31 (E.2.2), `num_ref_frames_in_pic_order_cnt_cycle` at most 255 (7.4.2.1.1).
const MOST_SCHEDULES: u32 = 32;
const MOST_CYCLE: u32 = 256;
/// The profiles whose sequence parameter set says its chroma format, bit depths and scaling lists (7.3.2.1.1).
const FORMATS_SAID: [u32; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// MaxBR of an H.264 level (ITU-T H.264 Table A-1), in 1,000 bit/s of the slices (times [`avc_rate_factors`] for the
/// stream): of the levels of a Blu-ray's video and those next to them, `None` for another.
#[must_use]
pub fn avc_max_bit_rate(level_idc: u32) -> Option<u64> {
    Some(match level_idc {
        30 => 10_000,
        31 => 14_000,
        32 | 40 => 20_000,
        41 | 42 => 50_000,
        _ => return None,
    })
}

/// `cpbBrNalFactor` and `cpbBrVclFactor` of an H.264 profile (ITU-T H.264 Table A-2): High's (100) 1,500 and 1,250, else
/// 1,200 and 1,000 (Baseline's, Main's and Extended's: a Blu-ray's video is Main or High).
#[must_use]
pub fn avc_rate_factors(profile_idc: u32) -> (u64, u64) {
    if profile_idc == 100 {
        (1_500, 1_250)
    } else {
        (1_200, 1_000)
    }
}

/// `Rxn` (bit/s) of H.264 video with the sequence parameter set `sps`: the rate its transport buffer empties at
/// (ITU-T H.222.0 2.14.3.1), 1.2 times `BitRate[SchedSelIdx]`: of the first schedule of its NAL HRD parameters (the lowest:
/// E.2.2 has each one higher than the one before), else Annex E's, `cpbBrNalFactor` times `MaxBR` of its level (rounded
/// down to a bit). `sps`: its bytes after the NAL unit's header, without emulation prevention. `None` when it cannot be
/// read, or says no NAL HRD parameters and a level that is not in [`avc_max_bit_rate`].
#[must_use]
pub fn avc_transport_rate(sps: &[u8]) -> Option<u64> {
    let said = Said::read(sps)?;
    let rate = match said.nal_rate {
        Some(rate) => rate,
        None => avc_rate_factors(said.profile)
            .0
            .checked_mul(avc_max_bit_rate(said.level)?)?,
    };
    Some(rate.checked_mul(12)? / 10).filter(|rate| *rate > 0)
}

/// [`avc_transport_rate`] of the first sequence parameter set in the Annex B `data` (a stream's first picture and the
/// headers before it).
pub(crate) fn avc_transport_rate_in(data: &[u8]) -> Option<u64> {
    avc_transport_rate(&first_sps(data)?)
}

/// How long (27 MHz) a transport packet takes to leave a transport buffer that empties at `rate` bit/s, rounded up (what
/// is sent no faster never holds more than the buffer). `None` for 0.
#[must_use]
pub fn transport_packet_ticks(rate: u64) -> Option<u64> {
    (rate > 0).then(|| (TRANSPORT_PACKET_BITS * CLOCK).div_ceil(rate))
}

/// The bits in a transport buffer that empties at `rate` bit/s, with a packet that comes `left` ticks (27 MHz) before the
/// buffer would have been empty (a bit that is in part gone is not counted).
#[must_use]
pub fn transport_held(left: u64, rate: u64) -> u64 {
    let gone = u128::from(left) * u128::from(rate) / u128::from(CLOCK);
    u64::try_from(gone)
        .unwrap_or(u64::MAX)
        .saturating_add(TRANSPORT_PACKET_BITS)
}

/// Whether [`transport_held`] is more than the 512 bytes of a transport buffer.
#[must_use]
pub fn transport_over(held: u64) -> bool {
    held > TRANSPORT_BUFFER_BITS
}

/// The longest `left` of [`transport_held`] at which a packet still leaves no more in the buffer than it holds.
pub(crate) fn transport_ahead(rate: u64) -> u64 {
    // left * rate / CLOCK <= buffer - packet, rounded down: left * rate < (buffer - packet + 1) * CLOCK.
    let room = (TRANSPORT_BUFFER_BITS - TRANSPORT_PACKET_BITS + 1) * CLOCK;
    (room - 1) / rate.max(1)
}

/// The bytes after the header of the first sequence parameter set (NAL unit type 7) in the Annex B `data`, without
/// emulation prevention (7.3.1), at most [`SPS_BYTES`] of them; those of the next start code's zero bytes are not its.
fn first_sps(data: &[u8]) -> Option<Vec<u8>> {
    let codes: Vec<usize> = data
        .windows(3)
        .enumerate()
        .filter(|(_, three)| *three == [0, 0, 1])
        .map(|(at, _)| at)
        .collect();
    let (number, code) = codes
        .iter()
        .enumerate()
        .find(|(_, code)| data.get(*code + 3).is_some_and(|header| header & 0x1F == 7))?;
    let end = codes.get(number + 1).copied().unwrap_or(data.len());
    let whole = data.get(code + 4..end)?;
    let zeros = whole.iter().rev().take_while(|byte| **byte == 0).count();
    let whole = whole.get(..whole.len() - zeros)?;
    let mut out = Vec::with_capacity(whole.len().min(SPS_BYTES));
    let mut zeros = 0;
    for byte in whole {
        if zeros >= 2 && *byte == 3 {
            zeros = 0;
            continue;
        }
        if out.len() >= SPS_BYTES {
            break;
        }
        out.push(*byte);
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
    }
    Some(out)
}

/// What a sequence parameter set says of the rate (7.3.2.1.1, E.1.1, E.1.2).
struct Said {
    profile: u32,
    level: u32,
    /// `BitRate[0]` of its NAL HRD parameters (bit/s), if it has them.
    nal_rate: Option<u64>,
}

impl Said {
    fn read(sps: &[u8]) -> Option<Self> {
        let mut bits = Bits { data: sps, at: 0 };
        let profile = bits.read(8)?;
        bits.skip(8)?;
        let level = bits.read(8)?;
        let _id = bits.ue()?;
        if FORMATS_SAID.contains(&profile) {
            bits.formats()?;
        }
        let _frame_num = bits.ue()?;
        bits.order()?;
        let _references = bits.ue()?;
        bits.skip(1)?;
        let _size = (bits.ue()?, bits.ue()?);
        if !bits.bit()? {
            bits.skip(1)?;
        }
        bits.skip(1)?;
        if bits.bit()? {
            let _cropped = (bits.ue()?, bits.ue()?, bits.ue()?, bits.ue()?);
        }
        let nal_rate = if bits.bit()? { bits.usability()? } else { None };
        Some(Self {
            profile,
            level,
            nal_rate,
        })
    }
}

/// The bits of a sequence parameter set, read from the first.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<bool> {
        let byte = self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1 == 1;
        self.at = self.at.checked_add(1)?;
        Some(bit)
    }

    /// `count` bits (no more than 32).
    fn read(&mut self, count: u32) -> Option<u32> {
        (count <= 32).then_some(())?;
        (0..count).try_fold(0_u32, |value, _| {
            Some(value.checked_shl(1).unwrap_or(0) | u32::from(self.bit()?))
        })
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        self.at = self.at.checked_add(count)?;
        (self.at <= self.data.len().saturating_mul(8)).then_some(())
    }

    /// `ue(v)` (9.1).
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0_u32;
        while !self.bit()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.read(zeros)?;
        (1_u32 << zeros).checked_sub(1)?.checked_add(rest)
    }

    /// `se(v)` (9.1.1).
    fn se(&mut self) -> Option<i64> {
        let code = i64::from(self.ue()?);
        let value = (code + 1) / 2;
        Some(if code % 2 == 0 { -value } else { value })
    }

    /// The chroma format, the bit depths and the scaling lists (7.3.2.1.1), passed over.
    fn formats(&mut self) -> Option<()> {
        let chroma = self.ue()?;
        if chroma == 3 {
            self.skip(1)?;
        }
        let _depths = (self.ue()?, self.ue()?);
        self.skip(1)?;
        if self.bit()? {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if self.bit()? {
                    self.scaling_list(if list < 6 { 16 } else { 64 })?;
                }
            }
        }
        Some(())
    }

    /// What a sequence parameter set says of the order the pictures are shown in (7.3.2.1.1), passed over.
    fn order(&mut self) -> Option<()> {
        match self.ue()? {
            0 => {
                let _order_bits = self.ue()?;
            }
            1 => {
                self.skip(1)?;
                let _offsets = (self.se()?, self.se()?);
                for _ in 0..self.ue().filter(|count| *count < MOST_CYCLE)? {
                    let _offset = self.se()?;
                }
            }
            _ => {}
        }
        Some(())
    }

    /// `scaling_list()` (7.3.2.1.1.1), passed over.
    fn scaling_list(&mut self, size: u32) -> Option<()> {
        let (mut last, mut next) = (8_i64, 8_i64);
        for _ in 0..size {
            if next != 0 {
                next = last.checked_add(self.se()?)?.rem_euclid(256);
            }
            if next != 0 {
                last = next;
            }
        }
        Some(())
    }

    /// `vui_parameters()` (E.1.1) up to the NAL HRD parameters: `BitRate[0]` of them, if there are.
    fn usability(&mut self) -> Option<Option<u64>> {
        if self.bit()? && self.read(8)? == 255 {
            self.skip(32)?;
        }
        if self.bit()? {
            self.skip(1)?;
        }
        if self.bit()? {
            self.skip(4)?;
            if self.bit()? {
                self.skip(24)?;
            }
        }
        if self.bit()? {
            let _places = (self.ue()?, self.ue()?);
        }
        if self.bit()? {
            self.skip(65)?;
        }
        if !self.bit()? {
            return Some(None);
        }
        // hrd_parameters() (E.1.2): cpb_cnt_minus1, bit_rate_scale and cpb_size_scale, then each schedule's rate first.
        let _schedules = self.ue().filter(|more| *more < MOST_SCHEDULES)?;
        let scale = self.read(4)?;
        self.skip(4)?;
        let value = u64::from(self.ue()?).checked_add(1)?;
        value.checked_shl(scale.checked_add(6)?).map(Some)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        avc_transport_rate, avc_transport_rate_in, transport_ahead, transport_held, transport_over,
        transport_packet_ticks,
    };

    #[derive(Default)]
    struct Writer {
        bits: Vec<bool>,
    }

    impl Writer {
        fn put(&mut self, value: u64, count: u32) -> &mut Self {
            let bits = (0..count).rev().map(|at| value >> at & 1 == 1);
            self.bits.extend(bits);
            self
        }

        fn ue(&mut self, value: u64) -> &mut Self {
            let long = (value + 1).ilog2();
            self.put(0, long).put(value + 1, long + 1)
        }

        fn bytes(&mut self) -> Vec<u8> {
            self.put(1, 1);
            while !self.bits.len().is_multiple_of(8) {
                self.bits.push(false);
            }
            let bytes = self.bits.chunks(8);
            bytes
                .map(|bits| bits.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit)))
                .collect()
        }
    }

    /// A 1080-line sequence parameter set of `profile` and `level`, with scaling lists (High) and, when `hrd` has them,
    /// NAL HRD parameters of these schedules (`bit_rate_value_minus1` and the scale).
    pub(crate) fn sps(profile: u64, level: u64, hrd: Option<(&[u64], u64)>) -> Vec<u8> {
        let mut w = Writer::default();
        w.put(profile, 8).put(0, 8).put(level, 8).ue(0);
        if profile == 100 {
            // 4:2:0 at 8 bits; scaling lists, the first said (each delta 1, then 0 to the end).
            w.ue(1).ue(0).ue(0).put(0, 1).put(1, 1).put(1, 1);
            w.ue(1);
            for _ in 1..16 {
                w.ue(0);
            }
            w.put(0, 7);
        }
        // frame_num of 8 bits; picture order type 1 with a cycle of 2; 4 references; 120 by 68 macroblocks, frames only,
        // cropped by 8 lines.
        w.ue(4).ue(1).put(0, 1).ue(1).ue(2).ue(2).ue(3).ue(4);
        w.ue(4).put(0, 1).ue(119).ue(67).put(1, 1).put(1, 1);
        w.put(1, 1).ue(0).ue(0).ue(0).ue(4);
        // VUI: a shape of its own, overscan, video signal type with colours, chroma places, the clock.
        w.put(1, 1).put(1, 1).put(255, 8).put(1, 16).put(1, 16);
        w.put(1, 1).put(0, 1);
        w.put(1, 1).put(5, 3).put(0, 1).put(1, 1).put(0x010101, 24);
        w.put(1, 1).ue(0).ue(0);
        w.put(1, 1).put(1001, 32).put(48_000, 32).put(1, 1);
        match hrd {
            Some((rates, scale)) => {
                w.put(1, 1)
                    .ue(rates.len() as u64 - 1)
                    .put(scale, 4)
                    .put(3, 4);
                for rate in rates {
                    w.ue(*rate).ue(99).put(0, 1);
                }
                w.put(23, 5).put(23, 5).put(23, 5).put(24, 5);
            }
            None => {
                w.put(0, 1);
            }
        }
        w.put(0, 1).put(0, 1).put(0, 1).bytes()
    }

    /// The NAL unit of the sequence parameter set `payload` in Annex B, with its emulation prevention bytes.
    pub(crate) fn annex_b_sps(payload: &[u8]) -> Vec<u8> {
        let mut data = vec![0, 0, 0, 1, 0x67];
        let mut zeros = 0;
        for byte in payload {
            if zeros == 2 && *byte <= 3 {
                data.push(3);
                zeros = 0;
            }
            zeros = if *byte == 0 { zeros + 1 } else { 0 };
            data.push(*byte);
        }
        data
    }

    /// M6.1767: the rate of the first schedule of the NAL HRD parameters, else the level's (Annex E), times 1.2.
    #[test]
    fn the_transport_rate_is_the_said_rate_or_the_levels() {
        // 8 Mbit/s in units of 64 bit/s (scale 0): 125,000.
        assert_eq!(
            avc_transport_rate(&sps(100, 41, Some((&[124_999], 0)))),
            Some(9_600_000)
        );
        // The first of two schedules.
        assert_eq!(
            avc_transport_rate(&sps(100, 41, Some((&[124_999, 312_499], 0)))),
            Some(9_600_000)
        );
        // 40 Mbit/s at a scale of 2 (256 bit/s): 156,250.
        assert_eq!(
            avc_transport_rate(&sps(100, 41, Some((&[156_249], 2)))),
            Some(48_000_000)
        );
        // No HRD: High at 4.0 and 4.1, Main at 4.0.
        assert_eq!(avc_transport_rate(&sps(100, 40, None)), Some(36_000_000));
        assert_eq!(avc_transport_rate(&sps(100, 41, None)), Some(90_000_000));
        assert_eq!(avc_transport_rate(&sps(77, 40, None)), Some(28_800_000));
        // A level not in the table: the said rate alone.
        assert_eq!(avc_transport_rate(&sps(77, 51, None)), None);
        assert_eq!(
            avc_transport_rate(&sps(77, 51, Some((&[124_999], 0)))),
            Some(9_600_000)
        );
    }

    /// M6.1767: what cannot be read, and the largest and the smallest rates there can be, are no trouble.
    #[test]
    fn a_sequence_parameter_set_that_is_odd_gives_no_rate_or_a_whole_one() {
        let whole = sps(100, 41, Some((&[124_999], 0)));
        for cut in 0..whole.len() - 1 {
            let rate = avc_transport_rate(&whole[..cut]);
            assert!(rate.is_none() || rate == Some(9_600_000), "{cut}: {rate:?}");
        }
        assert_eq!(avc_transport_rate(&[]), None);
        assert_eq!(avc_transport_rate(&[0; 64]), None);
        // The smallest: 64 bit/s. The largest: 2^32 - 1 units of 2^21 bit/s.
        assert_eq!(avc_transport_rate(&sps(100, 41, Some((&[0], 0)))), Some(76));
        let largest = avc_transport_rate(&sps(100, 41, Some((&[(1 << 32) - 2], 15))));
        assert_eq!(largest, Some(((1_u64 << 32) - 1) * (1 << 21) * 12 / 10));
        assert_eq!(transport_packet_ticks(0), None);
        assert_eq!(transport_packet_ticks(76), Some(534_315_790));
        assert_eq!(transport_packet_ticks(u64::MAX), Some(1));
        assert_eq!(transport_ahead(0), (2_593 * 27_000_000 - 1));
        assert_eq!(transport_ahead(u64::MAX), 0);
        assert_eq!(transport_held(u64::MAX, u64::MAX), u64::MAX);
    }

    /// M6.1767: a packet that comes at [`transport_ahead`] before the buffer is empty fills it, one a tick later overfills
    /// it; the buffer empties of a packet in [`transport_packet_ticks`].
    #[test]
    fn the_buffer_is_full_at_its_ahead() {
        for rate in [
            76, 7_200_000, 9_600_000, 24_000_000, 36_000_000, 47_999_999, 48_000_000, 90_000_000,
        ] {
            let ahead = transport_ahead(rate);
            assert!(!transport_over(transport_held(ahead, rate)), "{rate}");
            assert!(transport_over(transport_held(ahead + 1, rate)), "{rate}");
            let ticks = transport_packet_ticks(rate).unwrap();
            assert!(transport_held(ticks, rate) >= 2 * 188 * 8, "{rate}");
            assert!(transport_held(ticks - 1, rate) < 2 * 188 * 8, "{rate}");
        }
    }

    /// M6.1767: the first sequence parameter set of a picture, behind a delimiter, with its emulation prevention bytes
    /// taken out; none, none.
    #[test]
    fn the_rate_is_read_from_the_first_picture() {
        let mut data = vec![0, 0, 0, 1, 0x09, 0xF0];
        data.extend(annex_b_sps(&sps(100, 41, Some((&[124_999], 0)))));
        data.extend([0, 0, 0, 1, 0x68, 0xCE, 0x38, 0x80, 0, 0, 1, 0x65, 0x88]);
        assert_eq!(avc_transport_rate_in(&data), Some(9_600_000));
        assert_eq!(avc_transport_rate_in(&[0; 4_000]), None);
        assert_eq!(avc_transport_rate_in(&[0, 0, 1, 0x65, 1, 2, 3]), None);
        assert_eq!(avc_transport_rate_in(&[0, 0, 1, 0x67]), None);
    }
}
