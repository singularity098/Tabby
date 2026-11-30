//! Tabby on the desktop: the command line, then the window.

// No console window behind Tabby's on Windows (--help and --version print
// to the one they were typed in, if any).
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    attach_console();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut open = None;
    let mut fullscreen = None;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--fullscreen") => fullscreen = Some(true),
            Some("--windowed") => fullscreen = Some(false),
            Some("--version") => {
                println!("tabby {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!(
                    "Usage: tabby [--fullscreen|--windowed] [FILE]\n\n\
                     Opens a tab file (Guitar Pro 1-8, GPX, Power Tab, TablEdit, MusicXML) to edit, or\n\
                     imports a MIDI file or chiptune (NSF, SPC, VGM, SID, modules...) as tab.\n\n\
                     Environment:\n  TABBY_HOME      keep settings in this folder\n  \
                     SLINT_BACKEND   e.g. winit-software when no OpenGL is available"
                );
                return Ok(());
            }
            _ => open = Some(std::path::PathBuf::from(arg)),
        }
    }
    tabby::run(tabby::StartOptions { open, fullscreen })
}

/// A GUI program on Windows has no console of its own: borrow the one it
/// was started from, if any, so --help, --version and the log reach it.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
