//! DVD VM instruction constructors.

/// One DVD VM command.
pub type Cmd = [u8; 8];

/// Returns the high byte of a big-endian 16-bit value.
fn hi(value: u16) -> u8 {
    (value >> 8) as u8
}

/// Returns the low byte of a big-endian 16-bit value.
fn lo(value: u16) -> u8 {
    value as u8
}

/// Masks a general-purpose register number to the instruction field.
fn reg_byte(reg: u8) -> u8 {
    reg & 0x0F
}

/// Encodes a button number into the highlight byte field.
fn button_byte(button: u8) -> u8 {
    ((u16::from(button) & 0x3F) << 2) as u8
}

/// Constructs `Exit`.
pub fn exit() -> Cmd {
    [0x30, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
}

/// Constructs `JumpTT t`.
pub fn jump_tt(t: u8) -> Cmd {
    [0x30, 0x02, 0x00, 0x00, 0x00, t, 0x00, 0x00]
}

/// Constructs `JumpVTS_TT t`: title `t` of the title set that plays.
pub fn jump_vts_tt(t: u8) -> Cmd {
    [0x30, 0x03, 0x00, 0x00, 0x00, t, 0x00, 0x00]
}

/// Constructs `JumpSS VMGM pgcn p`.
pub fn jump_ss_vmgm_pgcn(p: u16) -> Cmd {
    [0x30, 0x06, hi(p), lo(p), 0x00, 0xC0, 0x00, 0x00]
}

/// Constructs `JumpSS VTSM vts v, ttn t, menu m` (M6.1301): menu `m` (3 root … 7 PTT) of title set `v`, for its title
/// `t` (byte 3 the title, byte 4 the set, byte 5 the VTSM domain `0x80` with the menu; as Encore writes it).
pub fn jump_ss_vtsm(vts: u8, ttn: u8, menu: u8) -> Cmd {
    [0x30, 0x06, 0x00, ttn, vts, 0x80 | (menu & 0x0F), 0x00, 0x00]
}

/// Constructs `CallSS VMGM pgcn p, rsm_cell r`: RSM goes back to the title's cell `r` (0: the cell that runs it).
pub fn call_ss_vmgm_pgcn(p: u16, rsm_cell: u8) -> Cmd {
    [0x30, 0x08, hi(p), lo(p), rsm_cell, 0xC0, 0x00, 0x00]
}

/// Constructs `RSM` (M6.528): back to the title at the point the menu was called from it. Menu PGCs only (a Link
/// instruction with sub-instruction 16; MPUCoder's VM instruction table).
pub fn rsm() -> Cmd {
    [0x20, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10]
}

/// Constructs `LinkPGCN p`.
pub fn link_pgcn(p: u16) -> Cmd {
    [0x20, 0x04, 0x00, 0x00, 0x00, 0x00, hi(p), lo(p)]
}

/// Constructs `LinkPGN g [, button b]`.
pub fn link_pgn(g: u8, button: u8) -> Cmd {
    [0x20, 0x06, 0x00, 0x00, 0x00, 0x00, button_byte(button), g]
}

/// Constructs `if (GPRM r == v) LinkPGN g`.
pub fn if_eq_link_pgn(reg: u8, value: u16, g: u8) -> Cmd {
    [
        0x20,
        0xA6,
        0x00,
        reg_byte(reg),
        hi(value),
        lo(value),
        0x00,
        g,
    ]
}

/// Constructs `if (GPRM r == v) LinkPGCN p`.
pub fn if_eq_link_pgcn(reg: u8, value: u16, p: u16) -> Cmd {
    [
        0x20,
        0xA4,
        0x00,
        reg_byte(reg),
        hi(value),
        lo(value),
        hi(p),
        lo(p),
    ]
}

/// Constructs `GPRM r = v` with an immediate value.
pub fn set_gprm(reg: u8, value: u16) -> Cmd {
    [
        0x71,
        0x00,
        0x00,
        reg_byte(reg),
        hi(value),
        lo(value),
        0x00,
        0x00,
    ]
}

/// Constructs `GPRM r += v` with an immediate value.
pub fn add_gprm(reg: u8, value: u16) -> Cmd {
    [
        0x73,
        0x00,
        0x00,
        reg_byte(reg),
        hi(value),
        lo(value),
        0x00,
        0x00,
    ]
}

/// Constructs `if (GPRM r == v) Goto line` (lines count from 1 in the command list).
pub fn if_eq_goto(reg: u8, value: u16, line: u8) -> Cmd {
    [
        0x00,
        0xA1,
        0x00,
        reg_byte(reg),
        hi(value),
        lo(value),
        0x00,
        line,
    ]
}

/// Constructs `if (SPRM s >= v) Goto line` (a compare with an immediate value: byte 1 = `1 << 7 | 4 << 4 | 1`).
pub fn if_sprm_ge_goto(sprm: u8, value: u16, line: u8) -> Cmd {
    [
        0x00,
        0xC1,
        0x00,
        0x80 | (sprm & 0x1F),
        hi(value),
        lo(value),
        0x00,
        line,
    ]
}

/// Constructs `NOP`.
pub fn nop() -> Cmd {
    [0x00; 8]
}

/// Constructs `SetTmpPML level, line`: the player asks whether its parental level may be raised to `level` for
/// this disc (its password); when it is, the commands go on at `line`, else at the next command.
pub fn set_tmp_pml(level: u8, line: u8) -> Cmd {
    [0x00, 0x03, 0x00, 0x00, 0x00, 0x00, level & 0x0F, line]
}

/// Constructs `GPRM d = GPRM s`.
pub fn mov_gprm(dst: u8, src: u8) -> Cmd {
    [
        0x61,
        0x00,
        0x00,
        reg_byte(dst),
        0x00,
        reg_byte(src),
        0x00,
        0x00,
    ]
}

/// Constructs `GPRM d = SPRM s` (M6.1670: SPRM8, the button the last menu showed, which a player keeps while a title
/// plays).
pub fn mov_gprm_sprm(dst: u8, sprm: u8) -> Cmd {
    [
        0x61,
        0x00,
        0x00,
        reg_byte(dst),
        0x00,
        0x80 | (sprm & 0x1F),
        0x00,
        0x00,
    ]
}

/// Constructs `SetHL_BTNN b`.
pub fn set_hl_btnn(button: u8) -> Cmd {
    [
        0x56,
        0x00,
        0x00,
        0x00,
        button_byte(button),
        0x00,
        0x00,
        0x00,
    ]
}

/// Constructs `SetHL_BTNN GPRM r`: highlight the button GPRM `r` holds, as SPRM8 holds it (button number × 1024).
pub fn set_hl_btnn_gprm(reg: u8) -> Cmd {
    [0x46, 0x00, 0x00, 0x00, 0x00, reg_byte(reg), 0x00, 0x00]
}

/// The value of SPRM8 (and of a GPRM for [`set_hl_btnn_gprm`]) that highlights `button` (one-based).
pub fn highlight_value(button: u8) -> u16 {
    u16::from(button & 0x3F) << 10
}

/// Constructs `SetSTN`: select the audio stream (0-based, `None` keeps the player's), and the subpicture stream
/// (0-based) with whether it is shown. Byte 3 = `0x80 | audio`, byte 4 = `0x80 | (on << 6) | subpicture`; a clear
/// top bit leaves that stream alone.
pub fn set_stn(audio: Option<u8>, subpicture: Option<(bool, u8)>) -> Cmd {
    let a = audio.map_or(0, |stream| 0x80 | (stream & 0x07));
    let s = subpicture.map_or(0, |(on, stream)| {
        0x80 | if on { 0x40 } else { 0 } | (stream & 0x1F)
    });
    [0x51, 0x01, 0x00, a, s, 0x00, 0x00, 0x00]
}

/// The PGC `LinkPGCN p` (as [`link_pgcn`] makes it, without a compare) links to (M6.1301).
pub(crate) fn link_pgcn_target(command: &Cmd) -> Option<u16> {
    match *command {
        [0x20, 0x04, 0x00, 0x00, 0x00, 0x00, high, low] => Some(u16::from_be_bytes([high, low])),
        _ => None,
    }
}

/// The title `JumpTT t` (as [`jump_tt`] makes it, without a compare) jumps to (M6.1301).
pub(crate) fn jump_tt_target(command: &Cmd) -> Option<u8> {
    match *command {
        [0x30, 0x02, 0x00, 0x00, 0x00, title, 0x00, 0x00] => Some(title),
        _ => None,
    }
}

/// Whether `command` is a jump a title set's menu cannot run as the VMGM's menus do (M6.1301; MPUCoder's table of
/// jumps): `JumpTT` (the VMGM's menus and the first play alone), `JumpVTS_TT` and `JumpVTS_PTT` (in the set itself),
/// `CallSS` (a title's), or a `LinkPGCN` (to a PGC of the domain that runs it), each with a compare too.
pub(crate) fn is_vmgm_only(command: &Cmd) -> bool {
    let [kind, sub, ..] = *command;
    match kind {
        0x30 => matches!(sub & 0x0F, 2 | 3 | 5 | 8),
        0x20 => sub & 0x0F == 4,
        _ => false,
    }
}

/// Constructs `if (GPRM a != GPRM b) CallSS VMGM pgcn p, rsm_cell r` ([`call_ss_vmgm_pgcn`]).
pub fn if_ne_regs_call_ss_vmgm_pgcn(a: u8, b: u8, p: u16, rsm_cell: u8) -> Cmd {
    [
        0x30,
        0x38,
        hi(p),
        lo(p),
        rsm_cell,
        0xC0,
        reg_byte(a),
        reg_byte(b),
    ]
}

/// Constructs `if (GPRM a == GPRM b) JumpSS VMGM pgcn p` (M6.1615; a jump compares registers alone). A title set's
/// menus run it too.
pub fn if_eq_regs_jump_ss_vmgm_pgcn(a: u8, b: u8, p: u16) -> Cmd {
    [
        0x30,
        0x26,
        hi(p),
        lo(p),
        0x00,
        0xC0,
        reg_byte(a),
        reg_byte(b),
    ]
}

/// Constructs `if (GPRM a == GPRM b) JumpTT t`.
#[allow(dead_code)]
pub fn if_eq_regs_jump_tt(a: u8, b: u8, t: u8) -> Cmd {
    [0x30, 0x22, 0x00, 0x00, 0x00, t, reg_byte(a), reg_byte(b)]
}

#[cfg(test)]
mod tests {
    use super::{
        call_ss_vmgm_pgcn, exit, if_eq_link_pgcn, if_eq_link_pgn, if_eq_regs_jump_tt,
        if_ne_regs_call_ss_vmgm_pgcn, jump_ss_vmgm_pgcn, jump_tt, jump_vts_tt, link_pgcn, link_pgn,
        mov_gprm, set_gprm, set_hl_btnn,
    };

    #[test]
    fn set_stn_matches_document() {
        assert_eq!(
            super::set_stn(Some(1), None),
            [0x51, 0x01, 0x00, 0x81, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            super::set_stn(None, Some((true, 2))),
            [0x51, 0x01, 0x00, 0x00, 0xC2, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            super::set_stn(None, Some((false, 0))),
            [0x51, 0x01, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00]
        );
    }

    #[test]
    fn constructors_match_document() {
        assert_eq!(exit(), [0x30, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(jump_tt(2), [0x30, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00]);
        assert_eq!(
            jump_vts_tt(2),
            [0x30, 0x03, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00]
        );
        assert_eq!(
            jump_ss_vmgm_pgcn(0x0102),
            [0x30, 0x06, 0x01, 0x02, 0x00, 0xC0, 0x00, 0x00]
        );
        assert_eq!(
            super::jump_ss_vtsm(2, 1, 3),
            [0x30, 0x06, 0x00, 0x01, 0x02, 0x83, 0x00, 0x00]
        );
        assert_eq!(
            call_ss_vmgm_pgcn(4, 0),
            [0x30, 0x08, 0x00, 0x04, 0x00, 0xC0, 0x00, 0x00]
        );
        assert_eq!(
            link_pgcn(0x0304),
            [0x20, 0x04, 0x00, 0x00, 0x00, 0x00, 0x03, 0x04]
        );
        assert_eq!(
            link_pgn(5, 3),
            [0x20, 0x06, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x05]
        );
        assert_eq!(
            if_eq_link_pgn(1, 3, 3),
            [0x20, 0xA6, 0x00, 0x01, 0x00, 0x03, 0x00, 0x03]
        );
        assert_eq!(
            if_eq_link_pgcn(2, 5, 7),
            [0x20, 0xA4, 0x00, 0x02, 0x00, 0x05, 0x00, 0x07]
        );
        assert_eq!(
            set_gprm(2, 5),
            [0x71, 0x00, 0x00, 0x02, 0x00, 0x05, 0x00, 0x00]
        );
        assert_eq!(
            mov_gprm(1, 0),
            [0x61, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            set_hl_btnn(3),
            [0x56, 0x00, 0x00, 0x00, 0x0C, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            if_ne_regs_call_ss_vmgm_pgcn(3, 5, 7, 0),
            [0x30, 0x38, 0x00, 0x07, 0x00, 0xC0, 0x03, 0x05]
        );
        assert_eq!(
            if_eq_regs_jump_tt(3, 5, 2),
            [0x30, 0x22, 0x00, 0x00, 0x00, 0x02, 0x03, 0x05]
        );
    }

    /// M6.1301: the links and jumps a title set's menu takes through the VMGM.
    #[test]
    fn jumps_are_told_apart() {
        assert_eq!(super::link_pgcn_target(&link_pgcn(0x0304)), Some(0x0304));
        assert_eq!(super::link_pgcn_target(&if_eq_link_pgcn(2, 5, 7)), None);
        assert_eq!(super::jump_tt_target(&jump_tt(9)), Some(9));
        assert_eq!(super::jump_tt_target(&if_eq_regs_jump_tt(3, 5, 2)), None);
        for vmgm_only in [
            jump_tt(1),
            jump_vts_tt(1),
            call_ss_vmgm_pgcn(4, 0),
            if_eq_link_pgcn(2, 5, 7),
            if_eq_regs_jump_tt(3, 5, 2),
            link_pgcn(3),
        ] {
            assert!(super::is_vmgm_only(&vmgm_only), "{vmgm_only:02x?}");
        }
        for anywhere in [
            exit(),
            jump_ss_vmgm_pgcn(3),
            super::jump_ss_vtsm(1, 1, 3),
            super::rsm(),
            link_pgn(1, 2),
            set_gprm(2, 5),
            set_hl_btnn(3),
            super::set_stn(Some(1), None),
        ] {
            assert!(!super::is_vmgm_only(&anywhere), "{anywhere:02x?}");
        }
    }

    #[test]
    fn register_fields_are_masked() {
        assert_eq!(
            set_gprm(16, 1),
            [0x71, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00]
        );
        assert_eq!(
            mov_gprm(16, 17),
            [0x61, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00]
        );
    }
}
