//! The app's manifest: Windows' version 6 common controls, so Settings'
//! boxes and lists are drawn in today's style instead of Windows 95's.
//! Only the app's window program needs it; the console tool and the test
//! fixture keep the linker's plain one.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        println!("cargo:rustc-link-arg-bin=windolive-app=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=windolive-app=/MANIFESTDEPENDENCY:type='win32' \
name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' \
publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
