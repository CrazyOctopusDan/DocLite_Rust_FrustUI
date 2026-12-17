//! Local preferences, mirroring the keys the Electron build keeps in
//! `localStorage`. The desktop build stores them as one small JSON document so
//! the ribbon layout survives a restart.
//!
//! ```json
//! {
//!   "doclite.theme": "light",
//!   "doclite.ribbonCollapsed": 0,
//!   "doclite.groupWidths": { "edit": 78 },
//!   "doclite.ribbonView": { "showLabels": true, "order": 0 }
//! }
//! ```

use serde_json::{Map, Value};
use std::path::PathBuf;

pub const THEME: &str = "doclite.theme";
pub const COLLAPSED: &str = "doclite.ribbonCollapsed";
pub const GROUP_WIDTHS: &str = "doclite.groupWidths";
pub const RIBBON_VIEW: &str = "doclite.ribbonView";
pub const LANGUAGE: &str = "doclite.language";

fn store_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("DocLite").join("prefs.json"))
}

pub struct Store {
    path: Option<PathBuf>,
    data: Map<String, Value>,
    dirty: bool,
}

impl Store {
    /// Reads the store, falling back to an empty document when the file is
    /// missing or malformed (a corrupt preference file must never block start).
    pub fn load() -> Self {
        let path = store_path();
        let data = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        Self {
            path,
            data,
            dirty: false,
        }
    }

    /// An in-memory store that never touches the disk; used by screenshot runs
    /// so the reference images stay reproducible.
    pub fn load_empty() -> Self {
        Self {
            path: None,
            data: Map::new(),
            dirty: false,
        }
    }

    pub fn group_widths(&self) -> std::collections::BTreeMap<String, f32> {
        let mut widths = std::collections::BTreeMap::new();
        if let Some(map) = self.get_object(GROUP_WIDTHS) {
            for (key, value) in map {
                if let Some(width) = value.as_f64() {
                    widths.insert(key.clone(), (width as f32).max(64.0));
                }
            }
        }
        widths
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(|v| v.as_str())
    }

    pub fn get_flag(&self, key: &str) -> Option<bool> {
        match self.data.get(key) {
            Some(Value::Bool(flag)) => Some(*flag),
            Some(Value::Number(number)) => Some(number.as_i64().unwrap_or(0) != 0),
            Some(Value::String(text)) => Some(text == "1" || text.eq_ignore_ascii_case("true")),
            _ => None,
        }
    }

    pub fn get_object(&self, key: &str) -> Option<&Map<String, Value>> {
        self.data.get(key).and_then(|v| v.as_object())
    }

    pub fn set(&mut self, key: &str, value: Value) {
        if self.data.get(key) != Some(&value) {
            self.data.insert(key.to_string(), value);
            self.dirty = true;
        }
    }

    pub fn set_flag(&mut self, key: &str, flag: bool) {
        self.set(key, Value::from(if flag { 1 } else { 0 }));
    }

    /// Writes the document back when something changed. Failures are ignored:
    /// preferences are best effort, the editor keeps working without them.
    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = serde_json::to_string_pretty(&Value::Object(self.data.clone()))
            .unwrap_or_else(|_| "{}".to_string());
        if std::fs::write(path, text).is_ok() {
            self.dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(json: &str) -> Store {
        Store {
            path: None,
            data: serde_json::from_str::<Value>(json)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default(),
            dirty: false,
        }
    }

    #[test]
    fn flags_accept_the_shapes_the_electron_build_wrote() {
        let store = store(r#"{"a": 1, "b": "0", "c": true, "d": "true", "e": 0}"#);
        assert_eq!(store.get_flag("a"), Some(true));
        assert_eq!(store.get_flag("b"), Some(false));
        assert_eq!(store.get_flag("c"), Some(true));
        assert_eq!(store.get_flag("d"), Some(true));
        assert_eq!(store.get_flag("e"), Some(false));
        assert_eq!(store.get_flag("missing"), None);
    }

    #[test]
    fn group_widths_never_load_below_the_minimum() {
        let store = store(r#"{"doclite.groupWidths": {"edit": 20, "styles": 120}}"#);
        let widths = store.group_widths();
        assert_eq!(widths.get("edit"), Some(&64.0));
        assert_eq!(widths.get("styles"), Some(&120.0));
    }

    #[test]
    fn malformed_document_loads_as_empty_preferences() {
        let store = store("not json at all");
        assert!(store.data.is_empty());
        assert_eq!(store.get_str(THEME), None);
    }
}
