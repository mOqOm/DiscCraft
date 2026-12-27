//! M6.1607: the command line loads Media Foundation (mfplat.dll, for the hardware encoders:
//! crates/platform/src/hw_video.rs) the first time it calls it, not as it starts (the linker's `/DELAYLOAD`, with its
//! helper in delayimp.lib), as the window's program does (apps/disccraft/build.rs): a Windows N edition has no Media
//! Foundation without its Media Feature Pack, and the command line did not start there. The platform crate looks for
//! the library before it calls it.

fn main() {
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if windows && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfplat.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}
