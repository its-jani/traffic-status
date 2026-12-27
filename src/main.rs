pub mod app;
pub mod cli;
pub mod config;
pub mod installer;
pub mod ipc;
pub mod process;
pub mod types;
pub mod ui;

use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;

use crate::app::TrafficStatusApp;
use crate::cli::handle_cli_args;
use crate::config::{clamp_position, AppConfig, ScreenBounds};
use crate::ipc::start_ipc_server;
use crate::types::IpcCommand;

fn main() -> eframe::Result<()> {
    install_panic_hook();

    let args: Vec<String> = std::env::args().collect();
    if handle_cli_args(&args) {
        return Ok(());
    }

    let port: u16 = std::env::var("TRAFFIC_STATUS_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8765);

    // Test if already running before opening window
    if cli::is_daemon_alive(port) {
        println!("🚦 Traffic Status daemon is already running on port {port}.");
        return Ok(());
    }

    let (tx, rx): (Sender<IpcCommand>, Receiver<IpcCommand>) = unbounded();

    // Eframe window options: Authentic vertical floating widget at top-right corner
    // Outer dimensions: 104x280px (full) or 104x116px (compact) at scale 1.0
    let config = AppConfig::load();
    let scale = config.scale;
    let base_height = if config.compact { 116.0 } else { 280.0 };
    let window_size = [104.0 * scale, base_height * scale];
    let initial_pos = match config.window.as_pos() {
        // Restore the dragged position, but never spawn off-screen after a
        // secondary monitor was disconnected.
        Some(pos) => {
            let (x, y) = clamp_position(
                pos,
                (window_size[0], window_size[1]),
                ScreenBounds::virtual_desktop(),
            );
            [x, y]
        }
        None => default_top_right(window_size[0]),
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(window_size)
            .with_min_inner_size([80.0 * scale, 96.0 * scale])
            .with_position(initial_pos)
            .with_transparent(true)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_mouse_passthrough(config.ghost)
            .with_title("Traffic Status"),
        ..Default::default()
    };

    eframe::run_native(
        "Traffic Status",
        native_options,
        Box::new(move |cc| {
            // Start the Tokio IPC server with a clone of the egui context so
            // every incoming POST wakes the UI immediately.
            let repaint_ctx = cc.egui_ctx.clone();
            std::thread::Builder::new()
                .name("ipc-server".to_string())
                .spawn(move || {
                    let rt = tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .enable_all()
                        .build()
                        .expect("Failed to create Tokio runtime");
                    rt.block_on(async move {
                        if let Err(e) = start_ipc_server(port, tx, Some(repaint_ctx)).await {
                            eprintln!("[Traffic Status] IPC Server error on port {port}: {e}");
                        }
                    });
                })
                .expect("Failed to spawn IPC thread");
            Ok(Box::new(TrafficStatusApp::new(cc, rx, config)))
        }),
    )
}

/// Default spawn point: top-right corner of the virtual desktop.
fn default_top_right(window_width: f32) -> [f32; 2] {
    let bounds = ScreenBounds::virtual_desktop();
    let margin = 28.0;
    let x = (bounds.x + bounds.width - window_width - margin).max(bounds.x);
    [x, bounds.y + margin]
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "Unknown panic"
        };
        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        eprintln!("🔥 [Traffic Status Panic] {payload} at {location}");
        default_hook(panic_info);
    }));
}
