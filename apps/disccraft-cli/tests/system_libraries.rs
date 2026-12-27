//! M6.1607: the libraries the program loads are all part of Windows 10 and 11, the N editions too
//! (packaging/windows/system-libraries.txt): Media Foundation (mfplat.dll, not in an N edition without its Media
//! Feature Pack) only when first called (build.rs), and the Visual C++ runtime only in a build without the target
//! feature crt-static, as the tests' are (the released programs are built with it). Up to 0.1.0-alpha.30 the program
//! loaded VCRUNTIME140.dll, VCRUNTIME140_1.dll and mfplat.dll as it started, and did not start on a PC without them.

#![cfg(all(windows, target_env = "msvc"))]
#![allow(clippy::unwrap_used)]

#[test]
fn it_loads_only_what_every_windows_has() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_disccraft-cli")).unwrap();
    let imports = disccraft_test_support::windows_imports::windows_imports(&program).unwrap();
    let dynamic_crt = !cfg!(target_feature = "crt-static");
    let refused = disccraft_test_support::windows_imports::not_allowed(&imports, dynamic_crt);
    assert!(refused.is_empty(), "{refused:?} of {imports:?}");
    assert!(
        imports
            .when_called
            .iter()
            .any(|name| name.eq_ignore_ascii_case("mfplat.dll")),
        "Media Foundation when first called: {imports:?}"
    );
}
