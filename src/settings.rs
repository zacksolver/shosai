//! View preferences, persisted as JSON in ~/.config/shosai-v2/settings.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub opacity: f32,
    pub font_size: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    pub highlight_line: bool,
    pub vivid: bool,
    pub auto_save: bool,
    /// Markdown files open in the preview.
    pub md_preview: bool,
    /// Rest the pointer on a menu title to open it.
    pub hover_menus: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            opacity: 0.86,
            font_size: 14.0,
            wrap: false,
            line_numbers: true,
            highlight_line: true,
            vivid: true,
            auto_save: true,
            md_preview: true,
            hover_menus: true,
        }
    }
}

fn path() -> PathBuf {
    if let Ok(p) = std::env::var("SHOSAI_SETTINGS") {
        return PathBuf::from(p);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("shosai-v2/settings.json")
}

impl Settings {
    pub fn load() -> Self {
        let mut s: Settings = std::fs::read_to_string(path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        s.font_size = s.font_size.clamp(8.0, 40.0);
        s.opacity = s.opacity.clamp(0.3, 1.0);
        s
    }
    pub fn save(&self) {
        let p = path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = crate::fileio::atomic_write(&p, t.as_bytes());
        }
    }
}
