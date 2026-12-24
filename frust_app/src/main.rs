#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! DocLite — FrustUI rebuild of the DocLite 0.47 Electron app.

mod app;
mod diff;
mod export;
mod export_rich;
mod formula;
mod htmlmd;
mod i18n;
mod icons;
mod markdown;
mod mermaid;
mod model;
mod paste;
mod print;
mod renderers;
mod theme;
mod ui;
mod win;

use app::DocLite;
use frust::{Decorations, DesktopConfig, DesktopIconData};

use std::path::Path;

/// Headless export used for verification and scripting:
/// `doclite --export <html|print-html|docx|doc|rtf|wps|txt|pdf> <input.md> [output]`.
fn run_cli_export(args: &[String]) -> i32 {
    let Some(kind) = args.first().map(|s| s.to_ascii_lowercase()) else {
        eprintln!("usage: doclite --export <html|print-html|docx|doc|rtf|wps|txt|pdf> <input.md> [output]");
        return 2;
    };
    let Some(input) = args.get(1).map(std::path::PathBuf::from) else {
        eprintln!("missing input file");
        return 2;
    };
    let (info, text) = match export::read_document(&input) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("read failed: {e}");
            return 1;
        }
    };
    let doc = markdown::parse(&text);
    let title = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "document".to_string());
    let ext = match kind.as_str() {
        "html" => "html",
        "print-html" => "print.html",
        "docx" => "docx",
        "doc" | "rtf" => "doc",
        "wps" => "wps",
        "txt" => "txt",
        "pdf" => "pdf",
        other => {
            eprintln!("unknown export kind: {other}");
            return 2;
        }
    };
    let output = args
        .get(2)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| input.with_extension(ext));
    let _ = info;
    let page = model::PageSetup::default();
    let base_dir = input.parent();
    let result = match kind.as_str() {
        "html" => std::fs::write(&output, export::standalone_html_for(&doc, &title, &page, base_dir)).map_err(|e| e.to_string()),
        "print-html" => {
            std::fs::write(&output, export::standalone_print_html_for(&doc, &title, &page, base_dir)).map_err(|e| e.to_string())
        }
        "docx" => std::fs::write(&output, export::docx_for(&doc, &page, base_dir)).map_err(|e| e.to_string()),
        "doc" | "rtf" | "wps" => {
            std::fs::write(&output, export::rtf_for(&doc, &page, base_dir).as_bytes()).map_err(|e| e.to_string())
        }
        "txt" => std::fs::write(&output, export::plain_text(&doc).as_bytes()).map_err(|e| e.to_string()),
        "pdf" => {
            let html = export::standalone_print_html_for(&doc, &title, &page, base_dir);
            export::export_pdf(&html, &output)
        }
        _ => unreachable!(),
    };
    match result {
        Ok(()) => {
            let size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
            println!("exported {} ({} bytes)", output.display(), size);
            0
        }
        Err(e) => {
            eprintln!("export failed: {e}");
            1
        }
    }
}

fn load_icon() -> Option<DesktopIconData> {
    // Small 48px asset: it is all the window needs for the taskbar/alt-tab
    // fallback and the title-bar/about logo, and the multi-size icon for the
    // taskbar is installed from the exe resources by `win::install_taskbar_icon`.
    let bytes = include_bytes!("../assets/doclite-48.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    DesktopIconData::from_rgba(img.into_raw(), w, h)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--export") {
        std::process::exit(run_cli_export(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("--printers") {
        let (list, default) = print::list_printers();
        let text = format!("default: {}\n{}", default, list.join("\n"));
        if let Some(out) = args.get(1) {
            let _ = std::fs::write(out, text);
        } else {
            println!("{text}");
        }
        std::process::exit(0);
    }
    if args.first().map(String::as_str) == Some("--print-pdf") {
        let Some(input) = args.get(1).map(std::path::PathBuf::from) else {
            std::process::exit(2);
        };
        let Some(output) = args.get(2).map(std::path::PathBuf::from) else {
            std::process::exit(2);
        };
        let printer = args
            .get(3)
            .cloned()
            .unwrap_or_else(|| "Microsoft Print to PDF".to_string());
        let Ok(text) = std::fs::read_to_string(&input) else {
            std::process::exit(1);
        };
        let doc = markdown::parse(&text);
        let page = model::PageSetup::default();
        let title = input
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".to_string());
        let result = print::print_document(
            &doc,
            &title,
            &page,
            &printer,
            1,
            "",
            Some(output.as_path()),
        );
        let code = match result {
            Ok(pages) => {
                let _ = std::fs::write(
                    output.with_extension("log"),
                    format!("ok pages={} printer={}", pages, printer),
                );
                0
            }
            Err(err) => {
                let _ = std::fs::write(output.with_extension("log"), format!("error: {}", err));
                1
            }
        };
        std::process::exit(code);
    }
    // Pin DirectX 12 on Windows unless the operator explicitly overrides
    // `WGPU_BACKEND`: wgpu's default adapter enumeration can land on a
    // Vulkan/GL adapter that access-violates a few seconds after the first
    // frame, so a plain double-click launch needs this pin.
    #[cfg(target_os = "windows")]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: single-threaded, before the window/renderer threads start.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    // The engine's desktop tier defaults to two 2048² RGBA atlas layers (32 MiB
    // GPU + system RAM). A 1024² layer still covers a full A4 content column
    // at 150% scaling, and the kernel keeps 8 layers of headroom; power users
    // can still override the official knob explicitly.
    if std::env::var_os("FRUST_ENGINE_ATLAS_SIZE").is_none() {
        // SAFETY: single-threaded, before the renderer creates its atlas.
        unsafe { std::env::set_var("FRUST_ENGINE_ATLAS_SIZE", "1024x1024") };
    }
    // `register_system_fonts` registers the UI faces (Microsoft YaHei Light /
    // Bold) with Frust before the shell starts, so the same bytes are not read
    // and registered a second time here.
    frust_markdown_editor::register_system_fonts();

    // Intentionally no explicit AppUserModelID: this unpackaged Win32 app
    // keeps Windows' implicit path-derived app identity so the shell resolves
    // its taskbar icon from the exe's embedded icon resources.
    let mut config = DesktopConfig::new()
        .with_app_name("DocLite")
        .with_initial_size((1280.0, 720.0))
        .with_min_size((760.0, 480.0))
        .with_decorations(Decorations::None)
        .with_persist_window_state(false);
    if let Some(icon) = load_icon() {
        config = config.with_window_icon(icon);
    }
    if let Err(error) = frust::run_desktop_config(DocLite, config) {
        eprintln!("DocLite failed to start: {error:?}");
    }
}