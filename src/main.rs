#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cronista::engine::stt::current_ram_mb;
use cronista::ui::app::CronistaApp;

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/cronista-256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Restricts Windows implicit DLL resolution to the application directory and System32,
/// eliminating current-working-directory (CWD) and `PATH` DLL preloading attacks.
#[cfg(windows)]
fn harden_dll_search_order() {
    use windows::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    };
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    }
}

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    harden_dll_search_order();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--benchmark-ram") {
        let ram = current_ram_mb();
        println!("cronista-rs idle RAM (headless): {ram:.2} MB");
        return Ok(());
    }
    // Linux: forward a dictation toggle to the running instance (bind this command to a
    // desktop custom shortcut on Wayland, where global key grabs are not available).
    #[cfg(target_os = "linux")]
    if args.iter().any(|a| a == "--toggle-dictation") {
        match cronista::ipc::send_command(cronista::ipc::IpcCommand::ToggleDictation) {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!("cronista: {e}");
                std::process::exit(1);
            }
        }
    }

    let theme_override = args
        .windows(2)
        .find(|w| w[0] == "--theme")
        .map(|w| w[1].clone());

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Cronista")
        // Wayland ignores runtime window icons; the compositor matches this
        // app id to packaging/linux/cronista.desktop to find the icon.
        .with_app_id("cronista")
        .with_decorations(false)
        .with_inner_size([1140.0, 748.0])
        .with_min_inner_size([640.0, 600.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Cronista",
        options,
        Box::new(move |cc| {
            Ok(Box::new(
                CronistaApp::new_with_theme(cc, theme_override.clone()).expect("init CronistaApp"),
            ))
        }),
    )
}
