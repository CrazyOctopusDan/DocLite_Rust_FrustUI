#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LangPref {
    System,
    Zh,
    En,
}

impl LangPref {
    pub fn key(self) -> &'static str {
        match self {
            LangPref::System => "system",
            LangPref::Zh => "zh",
            LangPref::En => "en",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "system" => Some(LangPref::System),
            "zh" => Some(LangPref::Zh),
            "en" => Some(LangPref::En),
            _ => None,
        }
    }
}

impl Lang {
    pub fn t(self, zh: &str, en: &str) -> String {
        match self {
            Lang::Zh => zh.to_string(),
            Lang::En => en.to_string(),
        }
    }

    pub fn is_en(self) -> bool {
        self == Lang::En
    }

    pub fn page_label(self, page: usize) -> String {
        match self {
            Lang::Zh => format!("第 {} 页", page),
            Lang::En => format!("Page {}", page),
        }
    }
}

pub fn resolve_language(pref: LangPref) -> Lang {
    match pref {
        LangPref::Zh => Lang::Zh,
        LangPref::En => Lang::En,
        LangPref::System => {
            if system_is_greater_china() {
                Lang::Zh
            } else {
                Lang::En
            }
        }
    }
}

fn locale_is_greater_china(locale: &str) -> bool {
    let v = locale.replace('_', "-").trim().to_lowercase();
    if v.is_empty() {
        return false;
    }
    let mut parts = v.split('-');
    let language = parts.next().unwrap_or("");
    if language == "zh" {
        return true;
    }
    matches!(
        parts.next(),
        Some("cn") | Some("hk") | Some("mo") | Some("tw")
    )
}

#[cfg(windows)]
fn system_is_greater_china() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let mut buffer = [0u16; 128];
    let len = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    if len <= 1 {
        // No locale available; the person reading the app is most often in the
        // Chinese UI, matching the original's Greater-China default.
        return true;
    }
    let bytes: Vec<u16> = buffer[..len as usize].to_vec();
    let locale = String::from_utf16_lossy(&bytes);
    locale_is_greater_china(locale.trim_end_matches('\0'))
}

#[cfg(not(windows))]
fn system_is_greater_china() -> bool {
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    locale_is_greater_china(&locale)
}

pub fn zoom_label(value: f32) -> String {
    format!("{}%", value.round() as i32)
}

pub fn encoding_label(encoding: &str) -> String {
    match encoding {
        "gb18030" => "GB18030".to_string(),
        "utf-16le" => "UTF-16 LE".to_string(),
        "utf-16be" => "UTF-16 BE".to_string(),
        _ => "UTF-8".to_string(),
    }
}
