//! PCI highlight information.

use super::{MuxError, invalid};

/// One highlight button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HliButton {
    /// Left edge, inclusive.
    pub x1: u16,
    /// Top edge, inclusive.
    pub y1: u16,
    /// Right edge, inclusive.
    pub x2: u16,
    /// Bottom edge, inclusive.
    pub y2: u16,
    /// Highlight colour set, 1..=3.
    pub color_set: u8,
    /// True when selecting the button triggers an action.
    pub auto_action: bool,
    /// Up adjacent button, 1-based.
    pub up: u8,
    /// Down adjacent button, 1-based.
    pub down: u8,
    /// Left adjacent button, 1-based.
    pub left: u8,
    /// Right adjacent button, 1-based.
    pub right: u8,
    /// VM command executed when the button is selected.
    pub command: [u8; 8],
}

/// Highlight information for one VOBU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hli {
    /// Highlight start presentation time, 90 kHz.
    pub start_ptm: u32,
    /// Buttons in order: the first button group's.
    pub buttons: Vec<HliButton>,
    /// The same buttons where a 4:3 television shows a 16:9 menu letterboxed: a second button group (display
    /// type letterbox; the first is then wide), at most 18 a group, as Encore writes a 16:9 menu. Empty for one
    /// group. Read: a later group whose display type has letterbox where the first's has not (M6.1309), so also
    /// empty for groups of wide and pan/scan.
    pub letterbox: Vec<HliButton>,
    /// The menu's picture is 16:9: BTN_MD says that its (first) button group is for wide, `0x1100` (with a letterbox
    /// group `0x2120`). A 4:3 menu's one group is for normal (4:3), `0x1000`, as the format asks for a 4:3 picture
    /// and Encore writes (M6.1312; it was `0x1100` too). Read: group 1's display type is not normal.
    pub wide: bool,
    /// Default button, 1-based, 0 = none.
    pub default_button: u8,
    /// Button number offset (Encore's menu Offset, BTN_OFN as Encore writes it): the first button is number
    /// `button_offset + 1` on the remote's number keys. 0 for most menus.
    pub button_offset: u8,
    /// Three SL_COLI entries.
    pub color_sets: [[u8; 8]; 3],
}

/// Offset of HLI inside PCI data.
pub const PCI_HLI_OFFSET: usize = 0x60;

const STATUS_OFFSET: usize = PCI_HLI_OFFSET;
const START_PTM_OFFSET: usize = 0x62;
const END_PTM_OFFSET: usize = 0x66;
const BUTTON_SEL_END_OFFSET: usize = 0x6A;
const BUTTON_MODE_OFFSET: usize = 0x6E;
const STARTING_BUTTON_OFFSET: usize = 0x70;
const NUM_BUTTONS_OFFSET: usize = 0x71;
const NUM_SELECTABLE_OFFSET: usize = 0x72;
const FORCED_SELECT_OFFSET: usize = 0x74;
const FORCED_ACTION_OFFSET: usize = 0x75;
const SL_COLI_OFFSET: usize = 0x76;
const BTN_IT_OFFSET: usize = 0x8E;

/// HLI_SS: highlight information of its own.
const STATUS_VALUE: u16 = 0x0001;
/// HLI_SS: the highlight information of the VOBU before goes on (read: Encore CS6 writes it in the VOBUs after a menu's
/// first, M6.1390).
const STATUS_SAME: u16 = 0x0002;
const END_PTM_VALUE: u32 = 0xFFFF_FFFF;
/// BTN_MD: the number of button groups (bits 13..12, 1 to 3) and each group's display type (bits 10..8, 6..4,
/// 2..0), the displays it is for: bit 0 wide (16:9), bit 1 letterbox, bit 2 pan/scan, none normal (4:3).
/// Source: US 2004/0151475 A1 [0343]–[0349] (`read_button_mode`). One group for normal: a 4:3 menu, as Encore
/// writes it (M6.1312).
const BUTTON_MODE_NORMAL: u16 = 0x1000;
/// One group for wide: a 16:9 menu of more than 18 buttons (Encore turns the buttons past 18 into objects).
const BUTTON_MODE_WIDE: u16 = 0x1100;
/// Two groups, wide and letterbox (Encore's 16:9 menu).
const BUTTON_MODE_WIDE_LETTERBOX: u16 = 0x2120;
/// BTN_MD's reserved bits: 15, 14, 11, 7 and 3.
const BUTTON_MODE_RESERVED: u16 = 0xC888;
/// A display type's letterbox bit.
const DISPLAY_LETTERBOX: u16 = 0b010;
/// The display type that is reserved for button group 2 (all three displays).
const DISPLAY_ALL: u16 = 0b111;
const SL_COLI_LEN: usize = 8;
const BTN_IT_LEN: usize = 18;
const BTN_IT_COUNT: usize = 36;
/// The entries of each group when there are two: the second group starts at entry 19.
const TWO_GROUP_LEN: usize = 18;
const HLI_TOTAL_LEN: usize = BTN_IT_OFFSET + BTN_IT_COUNT * BTN_IT_LEN;
const MAX_X: u16 = 720;
const MAX_Y: u16 = 576;

/// Write HLI into the 979-byte PCI data area.
pub fn write_hli(hli: &Hli, pci: &mut [u8]) -> Result<(), MuxError> {
    validate_hli(hli)?;
    if pci.len() < HLI_TOTAL_LEN {
        return Err(invalid("PCI buffer too small"));
    }

    pci.get_mut(PCI_HLI_OFFSET..HLI_TOTAL_LEN)
        .ok_or_else(|| invalid("PCI HLI area out of range"))?
        .fill(0);

    write_hli_header(hli, pci)?;
    write_sl_coli(hli, pci)?;
    write_btn_it(hli, pci)
}

/// Read HLI from the 979-byte PCI data area.
pub fn read_hli(pci: &[u8]) -> Result<Option<Hli>, MuxError> {
    let status_end = STATUS_OFFSET
        .checked_add(2)
        .ok_or_else(|| invalid("status offset overflow"))?;
    if pci.len() < status_end {
        return Err(invalid("PCI buffer too small"));
    }

    let status = get_u16_be(pci, STATUS_OFFSET)?;
    if status == 0 {
        return Ok(None);
    }
    if pci.len() < HLI_TOTAL_LEN {
        return Err(invalid("PCI buffer too small"));
    }

    let header = match read_hli_header(pci)? {
        Some(header) => header,
        None => return Ok(None),
    };
    let color_sets = read_color_sets(pci)?;
    let buttons = read_buttons(pci, 0, header.button_count)?;
    let letterbox = match header.groups.letterbox {
        Some(first) => read_buttons(pci, first, header.button_count)?,
        None => Vec::new(),
    };

    Ok(Some(Hli {
        start_ptm: header.start_ptm,
        buttons,
        letterbox,
        wide: header.groups.wide,
        default_button: header.default_button,
        button_offset: header.button_offset,
        color_sets,
    }))
}

struct HliHeader {
    start_ptm: u32,
    default_button: u8,
    button_offset: u8,
    button_count: usize,
    groups: ButtonGroups,
}

/// The button groups of a BTN_MD in BTN_IT.
struct ButtonGroups {
    /// The entries of each group: 36, 18 or 12.
    len: usize,
    /// The entry the letterbox group starts at: a later group whose display type has letterbox, where the first's
    /// has not.
    letterbox: Option<usize>,
    /// Group 1 is not for normal (4:3): the picture is 16:9.
    wide: bool,
}

/// The button groups of BTN_MD `mode`, every one the DVD-Video format allows (M6.1309; US 2004/0151475 A1 of Toshiba
/// and Pioneer, [0343]–[0349] and [0369], which lays out DVD-Video's BTN_MD and gives bit 15 to its own HD format):
/// one group of any display type (normal is the one for a 4:3 video: Encore's and, from M6.1312,
/// DiscCraft's 4:3 menu `0x1000`), two of different types and neither normal, group 2 not all three (Encore's 16:9 menu `0x2120`), or three
/// of wide, letterbox and pan/scan alone; the types of the groups not there are 0, and the reserved bits clear.
fn read_button_mode(mode: u16) -> Result<ButtonGroups, MuxError> {
    let types = [(mode >> 8) & 0x7, (mode >> 4) & 0x7, mode & 0x7];
    let [first, second, third] = types;
    let count = (mode >> 12) & 0x3;
    let allowed = match count {
        1 => second == 0 && third == 0,
        2 => first != 0 && second != 0 && second != DISPLAY_ALL && first != second && third == 0,
        3 => {
            types.iter().all(|kind| kind.is_power_of_two())
                && first != second
                && first != third
                && second != third
        }
        _ => false,
    };
    if !allowed || mode & BUTTON_MODE_RESERVED != 0 {
        return Err(invalid("bad HLI button mode"));
    }

    let count = usize::from(count);
    let len = BTN_IT_COUNT
        .checked_div(count)
        .ok_or_else(|| invalid("bad HLI button mode"))?;
    let letterbox = if first & DISPLAY_LETTERBOX == 0 {
        types
            .iter()
            .take(count)
            .position(|kind| kind & DISPLAY_LETTERBOX != 0)
            .and_then(|group| group.checked_mul(len))
    } else {
        None
    };
    Ok(ButtonGroups {
        len,
        letterbox,
        wide: first != 0,
    })
}

fn validate_hli(hli: &Hli) -> Result<(), MuxError> {
    let count = hli.buttons.len();
    let most = if hli.letterbox.is_empty() {
        BTN_IT_COUNT
    } else {
        TWO_GROUP_LEN
    };
    if count == 0 || count > most {
        return Err(invalid("button count out of range"));
    }
    if !hli.letterbox.is_empty() && hli.letterbox.len() != count {
        return Err(invalid("letterbox button count differs"));
    }
    if !hli.letterbox.is_empty() && !hli.wide {
        return Err(invalid("letterbox buttons of a 4:3 menu"));
    }
    if usize::from(hli.button_offset).saturating_add(count) > BTN_IT_COUNT {
        return Err(invalid("button number offset too large"));
    }
    if hli.default_button != 0 && usize::from(hli.default_button) > count {
        return Err(invalid("default button out of range"));
    }

    for button in hli.buttons.iter().chain(&hli.letterbox) {
        validate_button(button, count)?;
    }

    Ok(())
}

fn validate_button(button: &HliButton, count: usize) -> Result<(), MuxError> {
    if button.x2 >= MAX_X || button.y2 >= MAX_Y {
        return Err(invalid("button rectangle out of range"));
    }
    if button.x1 > button.x2 || button.y1 > button.y2 {
        return Err(invalid("inverted button rectangle"));
    }
    if !(1..=3).contains(&button.color_set) {
        return Err(invalid("button colour set out of range"));
    }

    validate_adjacency(button.up, count)?;
    validate_adjacency(button.down, count)?;
    validate_adjacency(button.left, count)?;
    validate_adjacency(button.right, count)?;

    Ok(())
}

fn validate_adjacency(value: u8, count: usize) -> Result<(), MuxError> {
    if value == 0 || usize::from(value) > count {
        return Err(invalid("button adjacency out of range"));
    }
    Ok(())
}

fn write_hli_header(hli: &Hli, pci: &mut [u8]) -> Result<(), MuxError> {
    let count = u8::try_from(hli.buttons.len()).map_err(|_| invalid("too many buttons for HLI"))?;

    put_u16_be(pci, STATUS_OFFSET, STATUS_VALUE)?;
    put_u32_be(pci, START_PTM_OFFSET, hli.start_ptm)?;
    put_u32_be(pci, END_PTM_OFFSET, END_PTM_VALUE)?;
    put_u32_be(pci, BUTTON_SEL_END_OFFSET, END_PTM_VALUE)?;
    let mode = if !hli.letterbox.is_empty() {
        BUTTON_MODE_WIDE_LETTERBOX
    } else if hli.wide {
        BUTTON_MODE_WIDE
    } else {
        BUTTON_MODE_NORMAL
    };
    put_u16_be(pci, BUTTON_MODE_OFFSET, mode)?;
    // Encore writes the menu's Offset as it is (0 for most menus).
    put_u8(pci, STARTING_BUTTON_OFFSET, hli.button_offset)?;
    put_u8(pci, NUM_BUTTONS_OFFSET, count)?;
    put_u8(pci, NUM_SELECTABLE_OFFSET, count)?;
    put_u8(pci, FORCED_SELECT_OFFSET, hli.default_button)?;
    put_u8(pci, FORCED_ACTION_OFFSET, 0)
}

fn read_hli_header(pci: &[u8]) -> Result<Option<HliHeader>, MuxError> {
    let status = get_u16_be(pci, STATUS_OFFSET)?;
    if status == 0 {
        return Ok(None);
    }
    if status != STATUS_VALUE && status != STATUS_SAME {
        return Err(invalid("bad HLI status"));
    }

    let groups = read_button_mode(get_u16_be(pci, BUTTON_MODE_OFFSET)?)?;

    let button_offset = get_u8(pci, STARTING_BUTTON_OFFSET)?;
    if usize::from(button_offset) >= BTN_IT_COUNT {
        return Err(invalid("bad HLI button offset"));
    }

    let button_count = usize::from(get_u8(pci, NUM_BUTTONS_OFFSET)?);
    if button_count == 0 || button_count > groups.len {
        return Err(invalid("bad HLI button count"));
    }

    let selectable = usize::from(get_u8(pci, NUM_SELECTABLE_OFFSET)?);
    if selectable != button_count {
        return Err(invalid("bad HLI selectable button count"));
    }

    let default_button = get_u8(pci, FORCED_SELECT_OFFSET)?;
    if default_button != 0 && usize::from(default_button) > button_count {
        return Err(invalid("bad HLI default button"));
    }

    let forced_action = get_u8(pci, FORCED_ACTION_OFFSET)?;
    if forced_action != 0 {
        return Err(invalid("bad HLI forced action button"));
    }

    let start_ptm = get_u32_be(pci, START_PTM_OFFSET)?;
    let end_ptm = get_u32_be(pci, END_PTM_OFFSET)?;
    // Until the next highlight (`END_PTM_VALUE`, DiscCraft's own), or a time after the start: Encore CS6 ends the highlight
    // of a menu with a duration at the menu's end (M6.1390).
    if end_ptm <= start_ptm {
        return Err(invalid("bad HLI end PTM"));
    }

    let button_sel_end = get_u32_be(pci, BUTTON_SEL_END_OFFSET)?;
    if !(start_ptm..=end_ptm).contains(&button_sel_end) {
        return Err(invalid("bad HLI button selection end PTM"));
    }

    Ok(Some(HliHeader {
        start_ptm,
        default_button,
        button_offset,
        button_count,
        groups,
    }))
}

fn write_sl_coli(hli: &Hli, pci: &mut [u8]) -> Result<(), MuxError> {
    for (index, src) in hli.color_sets.iter().enumerate() {
        let offset = sl_coli_offset(index)?;
        put_slice(pci, offset, src)?;
    }
    Ok(())
}

fn read_color_sets(pci: &[u8]) -> Result<[[u8; 8]; 3], MuxError> {
    let mut color_sets = [[0u8; 8]; 3];
    for (index, dst) in color_sets.iter_mut().enumerate() {
        let offset = sl_coli_offset(index)?;
        let src = get_slice(pci, offset, SL_COLI_LEN)?;
        dst.copy_from_slice(src);
    }
    Ok(color_sets)
}

fn write_btn_it(hli: &Hli, pci: &mut [u8]) -> Result<(), MuxError> {
    let groups = [(0, &hli.buttons), (TWO_GROUP_LEN, &hli.letterbox)];
    for (first, buttons) in groups {
        for (index, button) in buttons.iter().enumerate() {
            let entry = first
                .checked_add(index)
                .ok_or_else(|| invalid("button index overflow"))?;
            write_btn_entry(button, pci, entry_offset(entry)?)?;
        }
    }
    Ok(())
}

/// The `count` buttons of the group whose entries start at `first` (0, or 18 for a second group).
fn read_buttons(pci: &[u8], first: usize, count: usize) -> Result<Vec<HliButton>, MuxError> {
    let mut buttons = Vec::with_capacity(count);
    for index in 0..count {
        let entry = first
            .checked_add(index)
            .ok_or_else(|| invalid("button index overflow"))?;
        buttons.push(read_btn_entry(pci, entry_offset(entry)?, count)?);
    }
    Ok(buttons)
}

fn write_btn_entry(button: &HliButton, pci: &mut [u8], base: usize) -> Result<(), MuxError> {
    let x1_high = (button.x1 >> 4) & 0x3F;
    let x1_low = (button.x1 & 0xF) << 4;
    let x2_high = (button.x2 >> 8) & 0xF;
    let x2_low = button.x2 & 0xFF;

    let y1_high = (button.y1 >> 4) & 0x3F;
    let y1_low = (button.y1 & 0xF) << 4;
    let y2_high = (button.y2 >> 8) & 0xF;
    let y2_low = button.y2 & 0xFF;

    let auto_action = if button.auto_action { 1u8 << 6 } else { 0 };

    let byte0 = (button.color_set << 6)
        | u8::try_from(x1_high).map_err(|_| invalid("x1 high out of range"))?;
    let byte1 = u8::try_from(x1_low | x2_high).map_err(|_| invalid("x1/x2 out of range"))?;
    let byte2 = u8::try_from(x2_low).map_err(|_| invalid("x2 low out of range"))?;
    let byte3 = auto_action | u8::try_from(y1_high).map_err(|_| invalid("y1 high out of range"))?;
    let byte4 = u8::try_from(y1_low | y2_high).map_err(|_| invalid("y1/y2 out of range"))?;
    let byte5 = u8::try_from(y2_low).map_err(|_| invalid("y2 low out of range"))?;

    put_u8_at(pci, base, 0, byte0)?;
    put_u8_at(pci, base, 1, byte1)?;
    put_u8_at(pci, base, 2, byte2)?;
    put_u8_at(pci, base, 3, byte3)?;
    put_u8_at(pci, base, 4, byte4)?;
    put_u8_at(pci, base, 5, byte5)?;
    put_u8_at(pci, base, 6, button.up)?;
    put_u8_at(pci, base, 7, button.down)?;
    put_u8_at(pci, base, 8, button.left)?;
    put_u8_at(pci, base, 9, button.right)?;
    put_slice_at(pci, base, 10, &button.command)
}

fn read_btn_entry(pci: &[u8], base: usize, count: usize) -> Result<HliButton, MuxError> {
    let byte0 = get_u8_at(pci, base, 0)?;
    let byte1 = get_u8_at(pci, base, 1)?;
    let byte2 = get_u8_at(pci, base, 2)?;
    let byte3 = get_u8_at(pci, base, 3)?;
    let byte4 = get_u8_at(pci, base, 4)?;
    let byte5 = get_u8_at(pci, base, 5)?;
    let up = get_u8_at(pci, base, 6)?;
    let down = get_u8_at(pci, base, 7)?;
    let left = get_u8_at(pci, base, 8)?;
    let right = get_u8_at(pci, base, 9)?;

    let mut command = [0u8; 8];
    let cmd = get_slice_at(pci, base, 10, 8)?;
    command.copy_from_slice(cmd);

    let button = HliButton {
        x1: (u16::from(byte0 & 0x3F) << 4) | u16::from(byte1 >> 4),
        y1: (u16::from(byte3 & 0x3F) << 4) | u16::from(byte4 >> 4),
        x2: (u16::from(byte1 & 0x0F) << 8) | u16::from(byte2),
        y2: (u16::from(byte4 & 0x0F) << 8) | u16::from(byte5),
        color_set: byte0 >> 6,
        auto_action: (byte3 & 0x40) != 0,
        up,
        down,
        left,
        right,
        command,
    };

    validate_button(&button, count)?;
    Ok(button)
}

fn sl_coli_offset(index: usize) -> Result<usize, MuxError> {
    let delta = index
        .checked_mul(SL_COLI_LEN)
        .ok_or_else(|| invalid("SL_COLI index overflow"))?;
    SL_COLI_OFFSET
        .checked_add(delta)
        .ok_or_else(|| invalid("SL_COLI offset overflow"))
}

fn entry_offset(index: usize) -> Result<usize, MuxError> {
    let delta = index
        .checked_mul(BTN_IT_LEN)
        .ok_or_else(|| invalid("button index overflow"))?;
    BTN_IT_OFFSET
        .checked_add(delta)
        .ok_or_else(|| invalid("BTN_IT offset overflow"))
}

fn put_u8(buf: &mut [u8], offset: usize, value: u8) -> Result<(), MuxError> {
    let slot = buf
        .get_mut(offset)
        .ok_or_else(|| invalid("HLI write out of range"))?;
    *slot = value;
    Ok(())
}

fn put_u8_at(buf: &mut [u8], base: usize, delta: usize, value: u8) -> Result<(), MuxError> {
    let offset = base
        .checked_add(delta)
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    put_u8(buf, offset, value)
}

fn put_u16_be(buf: &mut [u8], offset: usize, value: u16) -> Result<(), MuxError> {
    put_slice(buf, offset, &value.to_be_bytes())
}

fn put_u32_be(buf: &mut [u8], offset: usize, value: u32) -> Result<(), MuxError> {
    put_slice(buf, offset, &value.to_be_bytes())
}

fn put_slice(buf: &mut [u8], offset: usize, src: &[u8]) -> Result<(), MuxError> {
    if src.is_empty() {
        return Ok(());
    }
    let end = offset
        .checked_add(src.len())
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    let dst = buf
        .get_mut(offset..end)
        .ok_or_else(|| invalid("HLI write out of range"))?;
    dst.copy_from_slice(src);
    Ok(())
}

fn put_slice_at(buf: &mut [u8], base: usize, delta: usize, src: &[u8]) -> Result<(), MuxError> {
    let offset = base
        .checked_add(delta)
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    put_slice(buf, offset, src)
}

fn get_u8(buf: &[u8], offset: usize) -> Result<u8, MuxError> {
    buf.get(offset)
        .copied()
        .ok_or_else(|| invalid("HLI read out of range"))
}

fn get_u8_at(buf: &[u8], base: usize, delta: usize) -> Result<u8, MuxError> {
    let offset = base
        .checked_add(delta)
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    get_u8(buf, offset)
}

fn get_u16_be(buf: &[u8], offset: usize) -> Result<u16, MuxError> {
    let bytes: [u8; 2] = get_slice(buf, offset, 2)?
        .try_into()
        .map_err(|_| invalid("bad u16"))?;
    Ok(u16::from_be_bytes(bytes))
}

fn get_u32_be(buf: &[u8], offset: usize) -> Result<u32, MuxError> {
    let bytes: [u8; 4] = get_slice(buf, offset, 4)?
        .try_into()
        .map_err(|_| invalid("bad u32"))?;
    Ok(u32::from_be_bytes(bytes))
}

fn get_slice(buf: &[u8], offset: usize, len: usize) -> Result<&[u8], MuxError> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    buf.get(offset..end)
        .ok_or_else(|| invalid("HLI read out of range"))
}

fn get_slice_at(buf: &[u8], base: usize, delta: usize, len: usize) -> Result<&[u8], MuxError> {
    let offset = base
        .checked_add(delta)
        .ok_or_else(|| invalid("HLI offset overflow"))?;
    get_slice(buf, offset, len)
}

#[cfg(test)]
mod tests {
    use super::{Hli, HliButton, MuxError, read_hli, write_hli};

    fn button_with_adj(up: u8, down: u8, left: u8, right: u8) -> HliButton {
        HliButton {
            x1: 10,
            y1: 10,
            x2: 100,
            y2: 100,
            color_set: 1,
            auto_action: false,
            up,
            down,
            left,
            right,
            command: [0u8; 8],
        }
    }

    #[test]
    fn round_trip_three_buttons() -> Result<(), MuxError> {
        let hli = Hli {
            start_ptm: 12345,
            buttons: vec![
                button_with_adj(2, 3, 1, 1),
                button_with_adj(3, 1, 2, 2),
                button_with_adj(1, 2, 3, 3),
            ],
            letterbox: Vec::new(),
            wide: false,
            default_button: 2,
            button_offset: 0,
            color_sets: [
                [1, 2, 3, 4, 5, 6, 7, 8],
                [9, 10, 11, 12, 13, 14, 15, 16],
                [17, 18, 19, 20, 21, 22, 23, 24],
            ],
        };

        let mut pci = vec![0u8; 979];
        write_hli(&hli, &mut pci)?;
        let got = read_hli(&pci)?.ok_or_else(|| MuxError::Invalid("missing HLI".to_string()))?;

        if got != hli {
            return Err(MuxError::Invalid("HLI round trip mismatch".to_string()));
        }
        Ok(())
    }

    #[test]
    fn btn_it_byte_exact() -> Result<(), MuxError> {
        let command = [0x20, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05];
        let button = HliButton {
            x1: 160,
            y1: 120,
            x2: 559,
            y2: 167,
            color_set: 1,
            auto_action: false,
            up: 3,
            down: 2,
            left: 1,
            right: 1,
            command,
        };
        let hli = Hli {
            start_ptm: 0,
            // Buttons 2 and 3 exist so the adjacency numbers of button 1 are valid.
            buttons: vec![button.clone(), button.clone(), button],
            letterbox: Vec::new(),
            wide: false,
            default_button: 1,
            button_offset: 0,
            color_sets: [[0u8; 8]; 3],
        };

        let mut pci = vec![0u8; 979];
        write_hli(&hli, &mut pci)?;

        let expected = [0x4A, 0x02, 0x2F, 0x07, 0x80, 0xA7, 3, 2, 1, 1];
        let got = pci
            .get(0x8E..0x98)
            .ok_or_else(|| MuxError::Invalid("missing BTN_IT bytes".to_string()))?;
        if got != &expected[..] {
            return Err(MuxError::Invalid("BTN_IT byte mismatch".to_string()));
        }

        let got_cmd = pci
            .get(0x98..0xA0)
            .ok_or_else(|| MuxError::Invalid("missing BTN_IT command".to_string()))?;
        if got_cmd != &command[..] {
            return Err(MuxError::Invalid("BTN_IT command mismatch".to_string()));
        }

        Ok(())
    }

    /// Encore CS6's 16:9 menu (2026-11-23, a 24-button menu set to 16:9, 18 buttons, Offset 5): BTN_MD `0x2120` (two
    /// groups, wide then letterbox), BTN_OFN 5, BTN_NS 18, the letterbox group from entry 19 with the same routes
    /// and commands. A 4:3 menu's Offset 0 is BTN_OFN 0.
    #[test]
    fn a_wide_menu_has_a_letterbox_group_as_encore_writes_it() -> Result<(), MuxError> {
        let wide = HliButton {
            x1: 196,
            y1: 303,
            x2: 262,
            y2: 312,
            ..button_with_adj(2, 2, 2, 2)
        };
        let letterbox = HliButton {
            y1: 287,
            y2: 294,
            ..wide.clone()
        };
        let mut hli = Hli {
            start_ptm: 0,
            buttons: vec![wide.clone(), wide],
            letterbox: vec![letterbox.clone(), letterbox],
            wide: true,
            default_button: 0,
            button_offset: 5,
            color_sets: [[0u8; 8]; 3],
        };
        let mut pci = vec![0u8; 979];
        write_hli(&hli, &mut pci)?;
        let header = pci.get(0x6E..0x72).map(<[u8]>::to_vec);
        assert_eq!(header, Some(vec![0x21, 0x20, 5, 2]));
        // Entry 19 (0x8E + 18 x 18): x 196..262, y 287..294.
        let entry = pci.get(0x1D2..0x1D8).map(<[u8]>::to_vec);
        assert_eq!(entry, Some(vec![0x4C, 0x41, 0x06, 0x11, 0xF1, 0x26]));
        assert_eq!(read_hli(&pci)?.as_ref(), Some(&hli));

        // One group for wide (a 16:9 menu of more than 18 buttons); a 4:3 menu's for normal, as Encore writes it
        // (M6.1312).
        hli.letterbox.clear();
        hli.button_offset = 0;
        write_hli(&hli, &mut pci)?;
        assert_eq!(pci.get(0x6E..0x71), Some(&[0x11, 0x00, 0][..]));
        assert_eq!(pci.get(0x1D2..0x1D8), Some(&[0u8; 6][..]));
        assert_eq!(read_hli(&pci)?.as_ref(), Some(&hli));
        hli.wide = false;
        write_hli(&hli, &mut pci)?;
        assert_eq!(pci.get(0x6E..0x71), Some(&[0x10, 0x00, 0][..]));
        assert_eq!(read_hli(&pci)?.as_ref(), Some(&hli));

        // Letterbox buttons are for a 16:9 menu.
        hli.letterbox = hli.buttons.clone();
        assert!(write_hli(&hli, &mut pci).is_err());
        hli.wide = true;

        // A second group holds 18 buttons at most, as many as the first.
        hli.buttons = vec![button_with_adj(1, 1, 1, 1); 19];
        hli.letterbox = hli.buttons.clone();
        assert!(write_hli(&hli, &mut pci).is_err());
        hli.buttons.truncate(3);
        hli.letterbox.truncate(2);
        assert!(write_hli(&hli, &mut pci).is_err());
        Ok(())
    }

    #[test]
    fn too_many_buttons_is_error() -> Result<(), MuxError> {
        let mut buttons = Vec::new();
        for _ in 0..37 {
            buttons.push(button_with_adj(1, 1, 1, 1));
        }
        let hli = Hli {
            start_ptm: 0,
            buttons,
            letterbox: Vec::new(),
            wide: false,
            default_button: 1,
            button_offset: 0,
            color_sets: [[0u8; 8]; 3],
        };

        let mut pci = vec![0u8; 979];
        if write_hli(&hli, &mut pci).is_ok() {
            return Err(MuxError::Invalid(
                "expected too many buttons error".to_string(),
            ));
        }
        Ok(())
    }

    /// M6.1390: the highlight of a menu with a duration in Encore CS6's discs ends with the menu, and goes on in the VOBUs after
    /// the first (HLI_SS 2). An end before the start is refused, and so is a selection that ends after the highlight.
    #[test]
    fn a_highlight_with_an_end_is_read() -> Result<(), MuxError> {
        let hli = Hli {
            start_ptm: 0x1518,
            buttons: vec![button_with_adj(1, 1, 1, 1)],
            letterbox: Vec::new(),
            wide: false,
            default_button: 0,
            button_offset: 0,
            color_sets: [[0u8; 8]; 3],
        };
        for (status, end, selection, read) in [
            (1_u16, 0x0338_8D28_u32, 0x0338_8D28_u32, true),
            (2, 0x0338_8D28, 0x0338_8D28, true),
            (1, 0xFFFF_FFFF, 0x0338_8D28, true),
            (1, 0x1518, 0x1518, false),
            (1, 0x0338_8D28, 0xFFFF_FFFF, false),
            (1, 0x0338_8D28, 0x1000, false),
        ] {
            let mut pci = vec![0u8; 979];
            write_hli(&hli, &mut pci)?;
            pci[0x60..0x62].copy_from_slice(&status.to_be_bytes());
            pci[0x66..0x6A].copy_from_slice(&end.to_be_bytes());
            pci[0x6A..0x6E].copy_from_slice(&selection.to_be_bytes());
            let got = read_hli(&pci);
            if read {
                assert_eq!(got?.as_ref(), Some(&hli));
            } else {
                assert!(got.is_err(), "{end:#x} {selection:#x}");
            }
        }
        Ok(())
    }

    #[test]
    fn corrupted_buffers_do_not_panic() -> Result<(), MuxError> {
        let short = [0u8; 10];
        if read_hli(&short).is_ok() {
            return Err(MuxError::Invalid("expected short buffer error".to_string()));
        }

        let mut pci = vec![0u8; 979];
        if let Some(slot) = pci.get_mut(0x60..0x62) {
            slot.copy_from_slice(&4u16.to_be_bytes());
        }
        if read_hli(&pci).is_ok() {
            return Err(MuxError::Invalid("expected bad status error".to_string()));
        }

        let mut pci = vec![0u8; 979];
        if let Some(slot) = pci.get_mut(0x60..0x62) {
            slot.copy_from_slice(&1u16.to_be_bytes());
        }
        if read_hli(&pci).is_ok() {
            return Err(MuxError::Invalid(
                "expected zero button count error".to_string(),
            ));
        }

        let mut short = vec![0u8; 10];
        let hli = Hli {
            start_ptm: 0,
            buttons: vec![button_with_adj(1, 1, 1, 1)],
            letterbox: Vec::new(),
            wide: false,
            default_button: 1,
            button_offset: 0,
            color_sets: [[0u8; 8]; 3],
        };
        if write_hli(&hli, &mut short).is_ok() {
            return Err(MuxError::Invalid("expected short write error".to_string()));
        }

        Ok(())
    }

    fn button_at(x: (u16, u16), y: (u16, u16), adjacent: [u8; 4], command: [u8; 8]) -> HliButton {
        let [up, down, left, right] = adjacent;
        HliButton {
            x1: x.0,
            y1: y.0,
            x2: x.1,
            y2: y.1,
            color_set: 1,
            auto_action: false,
            up,
            down,
            left,
            right,
            command,
        }
    }

    /// Encore CS6's 4:3 menu (M6.1301, 2026-12-18: a DVD folder with a 4:3 and a 16:9 menu, the 4:3 one in
    /// `VTS_01_0.VOB`; docs/encore-behavior.md 9.62): HL_GI, SL_COLI and BTN_IT of its NAV pack, four buttons, BTN_MD
    /// `0x1000` (one group of display type normal, which the format asks for a 4:3 video). DiscCraft read it as an
    /// error ("bad HLI button mode") until M6.1309. Its writer gives the same bytes (M6.1312; BTN_MD was `0x1100`).
    #[test]
    fn the_highlight_of_an_encore_4_3_menu_reads() -> Result<(), MuxError> {
        const HL_GI: [u8; 22] = [
            0x00, 0x01, 0x00, 0x00, 0x15, 0x18, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            0x10, 0x00, 0, 4, 4, 0, 0, 0,
        ];
        const SL_COLI: [[u8; 8]; 3] = [
            [0x65, 0x40, 0x88, 0xF0, 0x98, 0x70, 0x88, 0xF0],
            [0xCB, 0xA0, 0x88, 0x80, 0xFE, 0xD0, 0x88, 0x80],
            [0; 8],
        ];
        const BTN_IT: [[u8; 18]; 4] = [
            [
                0x45, 0x01, 0x40, 0x05, 0x00, 0xAA, 3, 3, 2, 2, 0x30, 0x06, 0, 0x07, 0, 0xC0, 0, 0,
            ],
            [
                0x57, 0xC2, 0x6C, 0x05, 0x00, 0xAA, 4, 4, 1, 1, 0x30, 0x06, 0, 0x06, 0, 0xC0, 0, 0,
            ],
            [
                0x45, 0x01, 0x40, 0x0D, 0xC1, 0x36, 1, 1, 4, 4, 0x30, 0x05, 0, 0x01, 0, 0x01, 0, 0,
            ],
            [
                0x57, 0xC2, 0x6C, 0x0D, 0xC1, 0x36, 2, 2, 3, 3, 0x56, 0x04, 0, 0, 0x10, 0, 0, 0x03,
            ],
        ];
        let mut encore = vec![0u8; 979];
        encore[0x60..0x76].copy_from_slice(&HL_GI);
        encore[0x76..0x8E].copy_from_slice(SL_COLI.as_flattened());
        encore[0x8E..0x8E + 4 * 18].copy_from_slice(BTN_IT.as_flattened());

        let hli = read_hli(&encore)?.ok_or_else(|| MuxError::Invalid("missing HLI".to_string()))?;
        let (left, right) = ((80, 320), (380, 620));
        let (top, bottom) = ((80, 170), (220, 310));
        let expected = Hli {
            start_ptm: 5400,
            buttons: vec![
                button_at(
                    left,
                    top,
                    [3, 3, 2, 2],
                    [0x30, 0x06, 0, 0x07, 0, 0xC0, 0, 0],
                ),
                button_at(
                    right,
                    top,
                    [4, 4, 1, 1],
                    [0x30, 0x06, 0, 0x06, 0, 0xC0, 0, 0],
                ),
                button_at(
                    left,
                    bottom,
                    [1, 1, 4, 4],
                    [0x30, 0x05, 0, 0x01, 0, 0x01, 0, 0],
                ),
                button_at(
                    right,
                    bottom,
                    [2, 2, 3, 3],
                    [0x56, 0x04, 0, 0, 0x10, 0, 0, 0x03],
                ),
            ],
            letterbox: Vec::new(),
            wide: false,
            default_button: 0,
            button_offset: 0,
            color_sets: SL_COLI,
        };
        assert_eq!(hli, expected);

        let mut ours = vec![0u8; 979];
        write_hli(&hli, &mut ours)?;
        assert_eq!(ours, encore);
        Ok(())
    }

    /// Three buttons from line `top`, routed among themselves.
    fn group(top: u16) -> Vec<HliButton> {
        (1..=3u8)
            .map(|number| HliButton {
                y1: top,
                y2: top + 50,
                ..button_with_adj(number % 3 + 1, number, number, number)
            })
            .collect()
    }

    /// A PCI of BTN_MD `mode` with `groups` where the format puts that many groups: from entry 1, 19 or 13 and 25.
    fn with_groups(mode: u16, groups: &[Vec<HliButton>]) -> Result<Vec<u8>, MuxError> {
        let hli = Hli {
            start_ptm: 0,
            buttons: groups.first().cloned().unwrap_or_default(),
            letterbox: Vec::new(),
            wide: false,
            default_button: 1,
            button_offset: 0,
            color_sets: [[0u8; 8]; 3],
        };
        let mut pci = vec![0u8; 979];
        write_hli(&hli, &mut pci)?;
        pci[0x6E..0x70].copy_from_slice(&mode.to_be_bytes());
        let len = 36 / groups.len().max(1);
        for (at, buttons) in groups.iter().enumerate().skip(1) {
            for (index, button) in buttons.iter().enumerate() {
                super::write_btn_entry(button, &mut pci, super::entry_offset(at * len + index)?)?;
            }
        }
        Ok(pci)
    }

    /// Every BTN_MD the DVD-Video format allows reads (US 2004/0151475 A1 [0343]–[0349], [0369]): one group of any
    /// display type (`0x1000`, normal, is Encore's 4:3 menu; `0x1100`, wide, DiscCraft's), two groups of different
    /// types none of them normal and group 2 not all three (`0x2120`, wide and letterbox, Encore's 16:9 menu), or three
    /// of wide, letterbox and pan/scan alone, 36, 18 or 12 entries a group. The buttons are group 1's; the letterbox
    /// buttons a later group's for letterbox, where group 1 is not for it; the picture is 16:9 where group 1 is not
    /// for normal. Anything else is an error, as before.
    #[test]
    fn every_button_mode_the_format_allows_reads() -> Result<(), MuxError> {
        let groups = [group(10), group(110), group(210)];
        let one = (0..=7u16).map(|kind| (0x1000 | kind << 8, 1, None));
        let more = [
            (0x2120, 2, Some(1)),
            (0x2140, 2, None),
            (0x2410, 2, None),
            (0x2420, 2, Some(1)),
            (0x2160, 2, Some(1)),
            (0x2340, 2, None),
            (0x2610, 2, None),
            (0x3124, 3, Some(1)),
            (0x3142, 3, Some(2)),
            (0x3214, 3, None),
        ];
        for (mode, count, letterbox) in one.chain(more) {
            let hli = read_hli(&with_groups(mode, &groups[..count])?)?;
            let letterbox = letterbox.map_or_else(Vec::new, |at: usize| groups[at].clone());
            assert_eq!(
                hli.as_ref().map(|hli| &hli.buttons),
                Some(&groups[0]),
                "{mode:#06x}"
            );
            let wide = (mode >> 8) & 0x7 != 0;
            assert_eq!(hli.as_ref().map(|hli| hli.wide), Some(wide), "{mode:#06x}");
            assert_eq!(hli.map(|hli| hli.letterbox), Some(letterbox), "{mode:#06x}");
        }

        let refused = [
            // No group; a display type for a group not there; a reserved bit (15 is the HD group flag of the
            // application's HD format, not DVD-Video's).
            0x0000, 0x0100, 0x1010, 0x1001, 0x9100, 0x5100, 0x1900, 0x1180, 0x1108,
            // Two groups: one normal, or none; the same type twice; group 2 for all three; a third type.
            0x2020, 0x2100, 0x2110, 0x2170, 0x2121,
            // Three groups: one for more than one display, the same twice, one for none.
            0x3123, 0x3125, 0x3324, 0x3112, 0x3120,
        ];
        for mode in refused {
            assert!(
                read_hli(&with_groups(mode, &groups)?).is_err(),
                "{mode:#06x}"
            );
        }

        // Twelve buttons a group of three.
        let thirteen = vec![button_with_adj(1, 1, 1, 1); 13];
        let pci = with_groups(0x1000, std::slice::from_ref(&thirteen))?;
        assert_eq!(
            read_hli(&pci)?.map(|hli| hli.buttons),
            Some(thirteen.clone())
        );
        assert!(read_hli(&with_groups(0x3124, &[thirteen])?).is_err());
        Ok(())
    }
}
