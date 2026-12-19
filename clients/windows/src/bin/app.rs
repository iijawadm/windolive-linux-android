//! `windolive-app.exe`: the Windows app (Start menu entry). No console.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.get(1).map(String::as_str) == Some(windolive_windows::win::update::APPLY_ARG) {
            std::process::exit(windolive_windows::win::update::apply(&args[2..]));
        }
        std::process::exit(windolive_windows::win::app::run());
    }
    #[cfg(not(windows))]
    {
        eprintln!("windolive-app runs on Windows only; on this OS use windolive-windows --fake");
        std::process::exit(2);
    }
}
