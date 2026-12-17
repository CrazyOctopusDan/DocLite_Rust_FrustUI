#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod i18n;
mod icons;
mod markdown;
mod prefs;
mod render;
mod source;
mod theme;
mod ui;

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/doclite-256.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes[..]));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        _ => return None,
    };
    Some(egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

fn main() {
    let mut screenshot: Option<std::path::PathBuf> = None;
    let args: Vec<String> = std::env::args().collect();
    let mut index = 1;
    while index < args.len() {
        if args[index] == "--screenshot" && index + 1 < args.len() {
            screenshot = Some(std::path::PathBuf::from(&args[index + 1]));
            index += 2;
        } else {
            index += 1;
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1280.0, 672.0])
        .with_min_inner_size([960.0, 640.0])
        .with_decorations(false)
        .with_title("Doc Lite")
        .with_app_id("doclite");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    } else {
        viewport = viewport.with_active(true).with_maximized(true);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let shot = screenshot.clone();
    let _ = eframe::run_native(
        "Doc Lite",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, shot.clone())))),
    );
}
