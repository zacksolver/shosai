//! Shosai: the Shosai text editor rewritten in Rust (egui + a rope buffer).
//! `shosai [files…]`, `--screenshot <png> [files…]`, `--stats <file>`.

mod app;
mod buffer;
mod editops;
mod editor;
mod fileio;
mod fileops;
mod highlight;
mod largeview;
mod lineindex;
mod linetools;
mod settings;
mod shot;
mod singleinstance;
mod theme;
mod waylanddnd;

use eframe::egui;
use std::path::PathBuf;

fn peak_rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).map(|l| l.split_whitespace().nth(1).unwrap_or("0").parse::<f64>().unwrap_or(0.0)))
        .unwrap_or(0.0)
        / 1024.0
}

/// `--stats <file>`: open it the way the window would and print JSON timings (no window).
fn stats(path: &std::path::Path) -> i32 {
    let t = std::time::Instant::now();
    let Ok(meta) = std::fs::metadata(path) else {
        eprintln!("There is no file at {}", path.display());
        return 1;
    };
    let (mode, lines) = if meta.len() > fileio::EDIT_LIMIT {
        let ix = lineindex::LineIndex::open(path, &|_| true).expect("index");
        ("large", ix.line_count())
    } else {
        let bytes = std::fs::read(path).expect("read");
        let (text, _) = fileio::decode(&bytes);
        let b = buffer::Buffer::new(&text);
        ("edit", b.len_lines() as u64)
    };
    println!(
        "{{\"mode\":\"{mode}\",\"lines\":{lines},\"seconds\":{:.3},\"peak_rss_mb\":{:.1}}}",
        t.elapsed().as_secs_f64(),
        peak_rss_mb()
    );
    0
}

fn main() {
    let mut files = Vec::new();
    let mut screenshot = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--stats" => {
                let p = args.next().unwrap_or_default();
                std::process::exit(stats(std::path::Path::new(&p)));
            }
            "--screenshot" => screenshot = Some(PathBuf::from(args.next().unwrap_or_else(|| "shosai.png".into()))),
            "--version" => {
                println!("shosai {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("Usage: shosai [files…]\n       shosai --stats <file>\n       shosai --screenshot <out.png> [files…]");
                return;
            }
            _ => files.push(PathBuf::from(a)),
        }
    }

    // One window per workspace: hand the files to the window already there.
    if screenshot.is_none() && std::env::var_os("SHOSAI_NEW_WINDOW").is_none() && singleinstance::forward(&files) {
        return;
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let drop_tx = tx.clone();
    let ctx_slot: std::sync::Arc<std::sync::OnceLock<egui::Context>> = Default::default();
    let socket = if screenshot.is_none() {
        let slot = ctx_slot.clone();
        singleinstance::listen(tx, move || {
            if let Some(c) = slot.get() {
                c.request_repaint();
            }
        })
    } else {
        None
    };

    let icon = eframe::icon_data::from_png_bytes(&[]).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id(singleinstance::APP_ID)
        .with_title("Shosai")
        .with_inner_size([1180.0, 780.0])
        .with_min_inner_size([780.0, 520.0])
        .with_transparent(true)
        .with_drag_and_drop(true);
    if let Some(i) = icon {
        viewport = viewport.with_icon(i);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        "Shosai",
        options,
        Box::new(move |cc| {
            let _ = ctx_slot.set(cc.egui_ctx.clone());
            // Files dropped on the window (winit only does this on X11).
            use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            let mut dnd = None;
            if let Ok(h) = cc.display_handle() {
                if let RawDisplayHandle::Wayland(w) = h.as_raw() {
                    let ctx = cc.egui_ctx.clone();
                    // SAFETY: the display is live now, and App::on_exit stops the listener before
                    // winit disconnects it.
                    dnd = unsafe { waylanddnd::start(w.display.as_ptr(), drop_tx, move || ctx.request_repaint()) };
                }
            }
            let mut app = app::App::new(cc, files, rx, screenshot);
            app.dnd = dnd;
            Ok(Box::new(app))
        }),
    );
    if let Some(s) = socket {
        let _ = std::fs::remove_file(s);
    }
    if let Err(e) = result {
        eprintln!("Shosai could not open a window: {e}");
        std::process::exit(1);
    }
}
