//! View preferences, persisted as JSON in ~/.config/shosai/settings.json.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many files File → Recent files remembers.
pub const RECENT_MAX: usize = 10;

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
    /// Files opened lately, newest first (File → Recent files).
    pub recent: Vec<PathBuf>,
    /// Touchpad scrolling is this many times faster than egui's 1:1 (the mouse wheel is not changed).
    pub touchpad_scroll_speed: f32,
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
            recent: Vec::new(),
            touchpad_scroll_speed: 3.0,
        }
    }
}

/// Where the settings live (SHOSAI_SETTINGS overrides, for tests).
pub fn path() -> PathBuf {
    if let Ok(p) = std::env::var("SHOSAI_SETTINGS") {
        return PathBuf::from(p);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("shosai/settings.json")
}

impl Settings {
    pub fn load_from(p: &Path) -> Self {
        let mut s: Settings = std::fs::read_to_string(p)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        s.font_size = s.font_size.clamp(8.0, 40.0);
        s.opacity = s.opacity.clamp(0.3, 1.0);
        s.recent.truncate(RECENT_MAX);
        s
    }
    /// Puts `p` at the top of the recent files (once), keeping at most RECENT_MAX.
    pub fn remember(&mut self, p: &Path) {
        if self.recent.first().is_some_and(|f| f == p) {
            return;
        }
        self.recent.retain(|f| f != p);
        self.recent.insert(0, p.to_path_buf());
        self.recent.truncate(RECENT_MAX);
    }
    pub fn forget(&mut self, p: &Path) {
        self.recent.retain(|f| f != p);
    }
    /// Saves to `p` (the window keeps the path it loaded from).
    pub fn save_to(&self, p: &Path) {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = crate::fileio::atomic_write(p, t.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_files_newest_first_no_duplicates_capped() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.remember(Path::new(&format!("/tmp/f{i}.txt")));
        }
        assert_eq!(s.recent.len(), RECENT_MAX);
        assert_eq!(s.recent[0], Path::new("/tmp/f14.txt"));
        s.remember(Path::new("/tmp/f10.txt"));
        assert_eq!(s.recent[0], Path::new("/tmp/f10.txt"));
        assert_eq!(s.recent.iter().filter(|p| *p == Path::new("/tmp/f10.txt")).count(), 1);
        assert_eq!(s.recent.len(), RECENT_MAX);
        s.forget(Path::new("/tmp/f10.txt"));
        assert!(!s.recent.contains(&PathBuf::from("/tmp/f10.txt")));
        // Old settings files without the list still load.
        let old: Settings = serde_json::from_str(r#"{"wrap": true}"#).unwrap();
        assert!(old.wrap && old.recent.is_empty());
    }
}
