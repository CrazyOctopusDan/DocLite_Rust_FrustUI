//! System font loading.
//!
//! DocLite does not embed any font files: the editor uses the fonts installed
//! with Windows (Microsoft YaHei / SimHei with Latin system fallbacks),
//! preferring CJK-capable TTF/TTC files. The same files are used for measuring
//! (by the core) and for drawing glyph runs, keeping caret, selection and
//! hit-testing exact.
//!
//! Windows has no italic CJK TTF here, so the italic faces reuse the upright
//! faces and the renderer applies a synthetic oblique shear (see `draw.rs`).

use frust::authoring::scene::FontHandle;
use frust::peniko::{Blob, FontData};
use markdown_editor_core::fonts::Fonts;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub(crate) use markdown_editor_core::fonts::Face;

/// Family name of the preferred sans-serif system font.
pub const SANS_FAMILY: &str = "Microsoft YaHei Light";
/// Family name of the preferred monospace/CJK system font.
pub const MONO_FAMILY: &str = "SimHei";

/// The UI faces used by the toolbar and status bar.
pub const SANS: Face = Face::Sans;
pub const SANS_BOLD: Face = Face::SansBold;
pub const SANS_ITALIC: Face = Face::SansItalic;
pub const MONO: Face = Face::Mono;

struct Effective {
    fonts: [&'static [u8]; 9],
    indices: [u32; 9],
    sans_family: &'static str,
}

/// Candidate paths for the external Computer Modern (KaTeX) formula fonts
/// shipped next to the executable in `fonts/`.
fn katex_candidates(name: &str) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let dir = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        out.push(dir.join("fonts").join(name));
        out.push(dir.join("assets").join("fonts").join(name));
        let mut up = dir.parent();
        for _ in 0..3 {
            if let Some(p) = up {
                out.push(p.join("assets").join("fonts").join(name));
                out.push(p.join("fonts").join(name));
                up = p.parent();
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join("assets").join("fonts").join(name));
        out.push(cwd.join("fonts").join(name));
        out.push(cwd.join("frust_app").join("assets").join("fonts").join(name));
    }
    out
}

fn load_katex(name: &str) -> Option<&'static [u8]> {
    for path in katex_candidates(name) {
        if let Ok(bytes) = std::fs::read(&path)
            && bytes.len() > 1024
        {
            return Some(Box::leak(bytes.into_boxed_slice()));
        }
    }
    // Single-file packages carry no `fonts/` sidecar, so embed the KaTeX
    // faces in the executable; without them formulas fall back to Cambria
    // and no longer match the Computer Modern look.
    match name {
        "KaTeX_Main-Regular.ttf" => {
            Some(&include_bytes!("../../../frust_app/assets/fonts/KaTeX_Main-Regular.ttf")[..])
        }
        "KaTeX_Math-Italic.ttf" => {
            Some(&include_bytes!("../../../frust_app/assets/fonts/KaTeX_Math-Italic.ttf")[..])
        }
        "KaTeX_Size2-Regular.ttf" => {
            Some(&include_bytes!("../../../frust_app/assets/fonts/KaTeX_Size2-Regular.ttf")[..])
        }
        _ => None,
    }
}

/// Reads a font file once per `effective()` call. Several faces (mono and
/// mono-bold both prefer SimHei, for example) resolve to the same file; caching
/// the leaked slice keeps one copy in memory instead of one per lookup.
fn load_cached(
    cache: &mut HashMap<String, &'static [u8]>,
    path: &str,
) -> Option<&'static [u8]> {
    if let Some(bytes) = cache.get(path) {
        return Some(*bytes);
    }
    if let Ok(bytes) = std::fs::read(path)
        && bytes.len() > 1024
    {
        let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        cache.insert(path.to_string(), leaked);
        return Some(leaked);
    }
    None
}

fn load_face(
    cache: &mut HashMap<String, &'static [u8]>,
    paths: &[String],
    index: u32,
) -> Option<(&'static [u8], u32)> {
    for path in paths {
        if let Some(bytes) = load_cached(cache, path) {
            return Some((bytes, index));
        }
    }
    None
}

fn load_first(
    cache: &mut HashMap<String, &'static [u8]>,
    candidates: &[(String, &'static str)],
) -> Option<(&'static [u8], &'static str)> {
    for (path, family) in candidates {
        if let Some(bytes) = load_cached(cache, path) {
            return Some((bytes, family));
        }
    }
    None
}

fn effective() -> &'static Effective {
    static EFFECTIVE: OnceLock<Effective> = OnceLock::new();
    EFFECTIVE.get_or_init(|| {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        let font = |name: &str| format!("{dir}\\Fonts\\{name}");
        let mut cache: HashMap<String, &'static [u8]> = HashMap::new();

        let (regular, sans_family) = load_first(
            &mut cache,
            &[
                (font("msyhl.ttc"), "Microsoft YaHei Light"),
                (font("msyh.ttc"), "Microsoft YaHei"),
                (font("Deng.ttf"), "DengXian"),
                (font("simhei.ttf"), "SimHei"),
                (font("segoeui.ttf"), "Segoe UI"),
                (font("arial.ttf"), "Arial"),
            ],
        )
        .expect("DocLite requires a system font in the Windows Fonts folder");
        let bold = load_first(
            &mut cache,
            &[
                (font("msyhbd.ttc"), "Microsoft YaHei"),
                (font("Dengb.ttf"), "DengXian"),
                (font("simhei.ttf"), "SimHei"),
                (font("segoeuib.ttf"), "Segoe UI"),
                (font("arialbd.ttf"), "Arial"),
            ],
        )
        .map_or(regular, |(bytes, _)| bytes);
        // The source mode and code blocks draw with the mono faces. Windows
        // ships no CJK monospace TTF that ab_glyph can parse (simsun is a
        // TTC), so use a CJK-capable TTF as well; Latin monospace system fonts
        // would render Chinese text as tofu.
        let mono = load_first(
            &mut cache,
            &[
                (font("simhei.ttf"), "SimHei"),
                (font("Deng.ttf"), "DengXian"),
                (font("consola.ttf"), "Consolas"),
                (font("cour.ttf"), "Courier New"),
            ],
        )
        .map_or(regular, |(bytes, _)| bytes);
        let mono_bold = load_first(
            &mut cache,
            &[
                (font("simhei.ttf"), "SimHei"),
                (font("Dengb.ttf"), "DengXian"),
                (font("consolab.ttf"), "Consolas"),
                (font("courbd.ttf"), "Courier New"),
            ],
        )
        .map_or(bold, |(bytes, _)| bytes);

        // Formula glyphs: Computer Modern via the KaTeX TTF files next to
        // the executable (Main = upright, Math-Italic = letters, Size2 =
        // large display operators such as integrals). Fall back to the
        // system Cambria fonts when the files are absent.
        let (math_bytes, math_index) = load_katex("KaTeX_Main-Regular.ttf")
            .map(|bytes| (bytes, 0))
            .or_else(|| load_face(&mut cache, &[font("cambria.ttc")], 1))
            .or_else(|| load_face(&mut cache, &[font("times.ttf")], 0))
            .unwrap_or((regular, 0));
        let math_italic = load_katex("KaTeX_Math-Italic.ttf").unwrap_or_else(|| {
            load_face(&mut cache, &[font("cambriai.ttf"), font("timesi.ttf")], 0)
                .map_or(regular, |(bytes, _)| bytes)
        });
        let math_big = load_katex("KaTeX_Size2-Regular.ttf").unwrap_or(math_bytes);

        // Italic UI faces share the upright files; `draw.rs` slants them.
        Effective {
            fonts: [
                regular,
                bold,
                regular,
                bold,
                mono,
                mono_bold,
                math_bytes,
                math_italic,
                math_big,
            ],
            indices: [0, 0, 0, 0, 0, 0, math_index, 0, 0],
            sans_family,
        }
    })
}

/// Family name of the effective sans-serif system font, for Frust's own
/// text fields.
pub(crate) fn sans_family() -> &'static str {
    effective().sans_family
}

/// The process-wide metrics of the effective fonts. The first call registers
/// the fonts with Frust, so the link bar's text field (and the application)
/// can use them too.
pub(crate) fn shared() -> &'static Arc<Fonts> {
    static SHARED: OnceLock<Arc<Fonts>> = OnceLock::new();
    SHARED.get_or_init(|| {
        let eff = effective();
        let fonts = eff.fonts;
        // Frust's own text fields only ask for the sans UI stack
        // (`Microsoft YaHei` Light + Bold). Mono and math faces are drawn via
        // the shared `FontHandle` below, so registering them as app fonts
        // would keep a second full copy of SimHei / KaTeX for nothing.
        let mut registered: Vec<usize> = Vec::new();
        for bytes in [fonts[0], fonts[1]] {
            let key = bytes.as_ptr() as usize;
            if !registered.contains(&key) {
                registered.push(key);
                frust::register_app_fonts(bytes.to_vec());
            }
        }
        let six = [fonts[0], fonts[1], fonts[2], fonts[3], fonts[4], fonts[5]];
        Arc::new(Fonts::with_math(
            six,
            (fonts[6], eff.indices[6]),
            fonts[7],
            fonts[8],
        ))
    })
}

/// Frust font handle of a face (the effective bytes, shared).
pub(crate) fn handle(face: Face) -> FontHandle {
    static HANDLES: OnceLock<Vec<FontData>> = OnceLock::new();
    let handles = HANDLES.get_or_init(|| {
        let eff = effective();
        eff.fonts
            .iter()
            .enumerate()
            .map(|(i, bytes)| {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(*bytes);
                FontData::new(Blob::new(data), eff.indices[i])
            })
            .collect()
    });
    FontHandle::new(handles[face as usize].clone())
}