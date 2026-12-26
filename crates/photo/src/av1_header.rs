//! M6.1513: the colours an AV1 sequence header says (AV1 Bitstream & Decoding Process Specification 1.0.0 with Errata 1,
//! 5.3 and 5.5), for an AVIF picture without a `colr` box: the AVIF's decoder takes its light by them, and an HLG one was
//! taken back to its numbers as PQ (the picture without anything said of its light).

/// The most bytes of an `av1C` box's OBUs looked through.
pub(crate) const MOST_BYTES: usize = 4096;

/// The primaries and the transfer (ITU-T H.273) that the first sequence header in the OBUs of the `av1C` box `config`
/// (AV1 Codec ISOBMFF Binding 1.2.0 2.3: four bytes, then the OBUs) says, when it says them.
pub(crate) fn of_config(config: &[u8]) -> Option<(u16, u16)> {
    of_obus(config.get(4..)?)
}

/// The primaries and the transfer that the first sequence header among the OBUs at the start of `obus` says (5.3: an
/// AV1 image item's data, AV1 Image File Format 1.1.0 2.1; the `av1C` box may leave it out there).
pub(crate) fn of_obus(mut obus: &[u8]) -> Option<(u16, u16)> {
    for _ in 0..64 {
        // 5.3.1, 5.3.2: obu_type (4 bits), obu_extension_flag, obu_has_size_field; 5.3.3: the extension's byte.
        let (&header, rest) = obus.split_first()?;
        let kind = (header >> 3) & 0x0F;
        let rest = if header & 0x04 != 0 {
            rest.get(1..)?
        } else {
            rest
        };
        let (body, next) = if header & 0x02 != 0 {
            let (size, rest) = leb128(rest)?;
            let size = usize::try_from(size).ok()?;
            (rest.get(..size)?, rest.get(size..)?)
        } else {
            (rest, &[][..])
        };
        // OBU_SEQUENCE_HEADER.
        if kind == 1 {
            return colours(body);
        }
        obus = next;
    }
    None
}

/// 4.10.5: a number of up to eight bytes, seven bits of each, the lowest first; and what follows it.
fn leb128(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for (index, &byte) in bytes.iter().enumerate().take(8) {
        value |= u64::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, bytes.get(index + 1..)?));
        }
    }
    None
}

/// The bits of a header, the highest of each byte first (4.10.2: f(n)).
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next `count` bits (up to 32).
    fn f(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.bytes.get(self.at / 8)?;
            let bit = (byte >> (7 - self.at % 8)) & 1;
            value = (value << 1) | u32::from(bit);
            self.at += 1;
        }
        Some(value)
    }

    /// 4.10.3: uvlc(), the number of leading zeros, then as many bits.
    fn uvlc(&mut self) -> Option<()> {
        let mut zeros = 0u32;
        while self.f(1)? == 0 {
            zeros += 1;
            if zeros >= 32 {
                return Some(());
            }
        }
        self.f(zeros).map(|_| ())
    }
}

/// The primaries and the transfer of a sequence header OBU's body (5.5.1 to 5.5.5), when its colour description is there.
fn colours(body: &[u8]) -> Option<(u16, u16)> {
    let mut bits = Bits { bytes: body, at: 0 };
    let profile = bits.f(3)?;
    let _still_picture = bits.f(1)?;
    let reduced = bits.f(1)? == 1;
    if reduced {
        let _level = bits.f(5)?;
    } else {
        operating_points(&mut bits)?;
    }
    let width_bits = bits.f(4)? + 1;
    let height_bits = bits.f(4)? + 1;
    let _width = bits.f(width_bits)?;
    let _height = bits.f(height_bits)?;
    if !reduced && bits.f(1)? == 1 {
        let _delta = bits.f(4)?;
        let _additional = bits.f(3)?;
    }
    // use_128x128_superblock, enable_filter_intra, enable_intra_edge_filter.
    let _tools = bits.f(3)?;
    if !reduced {
        tools(&mut bits)?;
    }
    // enable_superres, enable_cdef, enable_restoration.
    let _filters = bits.f(3)?;
    // 5.5.2: color_config().
    let high_bitdepth = bits.f(1)? == 1;
    if profile == 2 && high_bitdepth {
        let _twelve_bit = bits.f(1)?;
    }
    if profile != 1 {
        let _mono_chrome = bits.f(1)?;
    }
    if bits.f(1)? == 0 {
        return None;
    }
    let primaries = u16::try_from(bits.f(8)?).ok()?;
    let transfer = u16::try_from(bits.f(8)?).ok()?;
    Some((primaries, transfer))
}

/// What a sequence header that is not reduced has before its frame size: its timing, its decoder model and its
/// operating points (5.5.1, 5.5.3 to 5.5.5).
fn operating_points(bits: &mut Bits<'_>) -> Option<()> {
    let mut decoder_model = false;
    let mut buffer_delay_length = 0;
    if bits.f(1)? == 1 {
        // 5.5.3: timing_info().
        let _ticks = bits.f(32)?;
        let _scale = bits.f(32)?;
        if bits.f(1)? == 1 {
            bits.uvlc()?;
        }
        decoder_model = bits.f(1)? == 1;
        if decoder_model {
            // 5.5.4: decoder_model_info().
            buffer_delay_length = bits.f(5)? + 1;
            let _tick = bits.f(32)?;
            let _removal = bits.f(5)?;
            let _presentation = bits.f(5)?;
        }
    }
    let display_delay = bits.f(1)? == 1;
    let points = bits.f(5)? + 1;
    for _ in 0..points {
        let _idc = bits.f(12)?;
        if bits.f(5)? > 7 {
            let _tier = bits.f(1)?;
        }
        if decoder_model && bits.f(1)? == 1 {
            // 5.5.5: operating_parameters_info().
            let _decoder = bits.f(buffer_delay_length)?;
            let _encoder = bits.f(buffer_delay_length)?;
            let _low_delay = bits.f(1)?;
        }
        if display_delay && bits.f(1)? == 1 {
            let _delay = bits.f(4)?;
        }
    }
    Some(())
}

/// The tools a sequence header that is not reduced says after the three of every one (5.5.1).
fn tools(bits: &mut Bits<'_>) -> Option<()> {
    // enable_interintra_compound, enable_masked_compound, enable_warped_motion, enable_dual_filter.
    let _compound = bits.f(4)?;
    let order_hint = bits.f(1)? == 1;
    if order_hint {
        let _references = bits.f(2)?;
    }
    // seq_choose_screen_content_tools, else seq_force_screen_content_tools; then the same for integer_mv.
    let screen_content = if bits.f(1)? == 1 { 2 } else { bits.f(1)? };
    if screen_content > 0 && bits.f(1)? == 0 {
        let _integer_mv = bits.f(1)?;
    }
    if order_hint {
        let _hint_bits = bits.f(3)?;
    }
    Some(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::of_config;

    /// Bits written the highest first.
    #[derive(Default)]
    struct Written {
        bytes: Vec<u8>,
        at: usize,
    }

    impl Written {
        fn put(&mut self, count: u32, value: u32) -> &mut Self {
            for bit in (0..count).rev() {
                if self.at.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                let last = self.bytes.last_mut().unwrap();
                *last |= u8::try_from((value >> bit) & 1).unwrap() << (7 - self.at % 8);
                self.at += 1;
            }
            self
        }
    }

    /// A sequence header with its timing, its decoder model and two operating points, or a still picture's reduced one.
    fn sequence_header(reduced: bool, colours: Option<(u32, u32)>) -> Vec<u8> {
        let mut bits = Written::default();
        bits.put(3, 2)
            .put(1, u32::from(reduced))
            .put(1, u32::from(reduced));
        if reduced {
            bits.put(5, 8);
        } else {
            // Timing with an equal interval of 3 ticks (uvlc 2: 011), a decoder model of 10-bit delays.
            bits.put(1, 1)
                .put(32, 1001)
                .put(32, 60_000)
                .put(1, 1)
                .put(3, 0b011);
            bits.put(1, 1)
                .put(5, 9)
                .put(32, 90_000)
                .put(5, 31)
                .put(5, 31);
            bits.put(1, 1).put(5, 1);
            // The first with a tier, its parameters and its display delay; the second with neither.
            bits.put(12, 0x101)
                .put(5, 9)
                .put(1, 0)
                .put(1, 1)
                .put(10, 7)
                .put(10, 8)
                .put(1, 0);
            bits.put(1, 1).put(4, 3);
            bits.put(12, 0).put(5, 4).put(1, 0).put(1, 0);
        }
        // 1920 x 1080 in 11 bits.
        bits.put(4, 10).put(4, 10).put(11, 1919).put(11, 1079);
        if !reduced {
            bits.put(1, 1).put(4, 5).put(3, 2);
        }
        bits.put(3, 0b011);
        if !reduced {
            // Order hints, screen content chosen per frame, integer motion vectors forced.
            bits.put(4, 0)
                .put(1, 1)
                .put(2, 3)
                .put(1, 1)
                .put(1, 0)
                .put(1, 1)
                .put(3, 6);
        }
        bits.put(3, 0b010);
        // 10 bits of profile 2, not 12; not one plane.
        bits.put(1, 1).put(1, 0).put(1, 0);
        match colours {
            Some((primaries, transfer)) => {
                bits.put(1, 1).put(8, primaries).put(8, transfer).put(8, 9)
            }
            None => bits.put(1, 0),
        };
        bits.put(1, 0).put(2, 0).put(1, 0).put(1, 1);
        bits.bytes
    }

    /// An `av1C` box's contents: its four bytes, a temporal delimiter OBU, then the sequence header OBU (with its size, or
    /// as the last without).
    fn config(header: &[u8], sized: bool) -> Vec<u8> {
        let mut config = vec![0x81, 0x48, 0x0C, 0, 0x12, 0];
        if sized {
            config.push(0x0A);
            let length = header.len();
            // (In two bytes: leb128 allows it.)
            config.push(u8::try_from(length & 0x7F).unwrap() | 0x80);
            config.push(u8::try_from(length >> 7).unwrap());
        } else {
            config.push(0x08);
        }
        config.extend_from_slice(header);
        config
    }

    /// M6.1513: the colours are found after every part of the header that comes before them; one without them, and one cut
    /// short, says nothing.
    #[test]
    fn a_sequence_header_says_its_colours() {
        for reduced in [false, true] {
            for sized in [true, false] {
                let header = sequence_header(reduced, Some((9, 18)));
                assert_eq!(
                    of_config(&config(&header, sized)),
                    Some((9, 18)),
                    "{reduced} {sized}"
                );
                let header = sequence_header(reduced, Some((9, 16)));
                assert_eq!(of_config(&config(&header, sized)), Some((9, 16)));
                let header = sequence_header(reduced, None);
                assert_eq!(of_config(&config(&header, sized)), None);
                let header = sequence_header(reduced, Some((9, 18)));
                let cut = config(&header, sized);
                assert_eq!(of_config(&cut[..cut.len() - 4]), None);
            }
        }
        assert_eq!(of_config(&[0x81, 0x48]), None);
    }
}
