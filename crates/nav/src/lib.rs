//! DiscCraft navigation compiler (L2).
//!
//! Compiles project links into DVD VM commands for the M3 navigation model.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::cognitive_complexity
)]
#![forbid(unsafe_code)]

mod cmd;
mod compile;
mod place;

pub use cmd::{
    Cmd, add_gprm, call_ss_vmgm_pgcn, exit, if_eq_goto, if_eq_link_pgcn, if_eq_link_pgn,
    if_sprm_ge_goto, jump_ss_vmgm_pgcn, jump_ss_vtsm, jump_tt, jump_vts_tt, link_pgcn, link_pgn,
    mov_gprm, rsm, set_gprm, set_hl_btnn, set_tmp_pml,
};
pub use compile::{
    ChapterEnd, ChapterPlaylistNav, CompiledNav, HiddenKind, HiddenPgc, MAX_PGC_COMMANDS,
    MENU_LOOPS_GPRM, MenuNav, NavError, PLAYLIST_AND_OVERRIDE_GPRMS, TitleNav, compile,
    counted_loop_to_program,
};
pub use place::{AsideMenus, DiscMenus, TitleSetMenus, VmgmMenu, place_menus};
