//! `full_speed <process id>…` (M6.1342): has Windows not slow these programs down to save power
//! ([`disccraft_platform::priority::full_speed`]). `cargo xtask test` runs it for each test program it starts, as xtask
//! itself calls no foreign function (AGENTS.md rule 1). Without a number it does nothing.

fn main() {
    for process in std::env::args().skip(1).filter_map(|id| id.parse().ok()) {
        if !disccraft_platform::priority::full_speed(process) {
            eprintln!("the program {process} may still be slowed down");
        }
    }
}
