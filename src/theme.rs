//! Follows the Omarchy theme live: a theme switch rewrites
//! `~/.local/state/omarchy/current/theme/colors.toml`; we poll its mtime and re-read it,
//! so the app never keeps a look of its own.

use eframe::egui::Color32;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub colors: HashMap<String, Color32>,
    /// Hyprland's decoration:rounding, in pixels.
    pub radius: f32,
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// `key = "#rrggbb"` lines (single or double quotes), like the Qt app's regex.
pub fn parse_colors(text: &str) -> HashMap<String, Color32> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim_start();
        let Some((key, rest)) = line.split_once('=') else { continue };
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            continue;
        }
        let rest = rest.trim_start();
        let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        let body = &rest[1..];
        if body.len() < 8 || body.as_bytes()[7] as char != q {
            continue;
        }
        if let Some(c) = parse_hex(&body[..7]) {
            out.insert(key.to_string(), c);
        }
    }
    out
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn lightness(c: Color32) -> f32 {
    let max = c.r().max(c.g()).max(c.b()) as f32 / 255.0;
    let min = c.r().min(c.g()).min(c.b()) as f32 / 255.0;
    (max + min) / 2.0
}

impl Default for Theme {
    fn default() -> Self {
        Theme { colors: HashMap::new(), radius: 0.0 }
    }
}

impl Theme {
    fn get(&self, key: &str, fallback: &str) -> Color32 {
        self.colors.get(key).copied().unwrap_or_else(|| parse_hex(fallback).unwrap())
    }
    /// Any colour from colors.toml by key, or the fallback.
    pub fn value(&self, key: &str, fallback: Color32) -> Color32 {
        self.colors.get(key).copied().unwrap_or(fallback)
    }
    pub fn accent(&self) -> Color32 { self.get("accent", "#FFD60A") }
    pub fn background(&self) -> Color32 { self.get("background", "#1d2021") }
    pub fn darker_background(&self) -> Color32 { self.get("darker_background", "#141617") }
    pub fn lighter_background(&self) -> Color32 { self.get("lighter_background", "#282c2c") }
    pub fn foreground(&self) -> Color32 { self.get("foreground", "#d4be98") }
    #[allow(dead_code)]
    pub fn muted(&self) -> Color32 { self.get("muted", "#7c7f74") }
    pub fn selection(&self) -> Color32 { self.get("selection", "#32302f") }
    pub fn warning(&self) -> Color32 { self.colors.get("yellow").copied().unwrap_or_else(|| self.accent()) }
    pub fn danger(&self) -> Color32 { self.get("red", "#e06c75") }
    pub fn is_light(&self) -> bool { lightness(self.background()) > 0.6 }
    /// Secondary text.
    pub fn subtle(&self) -> Color32 { blend(self.foreground(), self.background(), 0.45) }
    /// Black or white, whichever reads on the accent (WCAG relative luminance).
    #[allow(dead_code)]
    pub fn accent_foreground(&self) -> Color32 {
        let c = self.accent();
        let lin = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let l = 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
        if l > 0.179 { Color32::BLACK } else { Color32::WHITE }
    }
}

/// Watches colors.toml (polled; a theme switch swaps symlinks, which inotify on one path misses).
pub struct ThemeWatcher {
    path: PathBuf,
    last_check: Instant,
    last_mtime: Option<SystemTime>,
    pub theme: Theme,
}

pub fn theme_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SHOSAI_THEME_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".local/state/omarchy/current")
}

fn hypr_rounding() -> f32 {
    let out = std::process::Command::new("hyprctl")
        .args(["-j", "getoption", "decoration:rounding"])
        .output();
    if let Ok(o) = out {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
            if let Some(i) = v.get("int").and_then(|x| x.as_f64()) {
                return i as f32;
            }
        }
    }
    0.0
}

impl ThemeWatcher {
    pub fn new() -> Self {
        let mut w = ThemeWatcher {
            path: theme_dir().join("theme/colors.toml"),
            last_check: Instant::now() - Duration::from_secs(10),
            last_mtime: None,
            theme: Theme::default(),
        };
        w.theme.radius = hypr_rounding();
        w.poll();
        w
    }

    /// True when the theme changed. Cheap: one stat per second at most.
    pub fn poll(&mut self) -> bool {
        if self.last_check.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.last_check = Instant::now();
        let mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if mtime == self.last_mtime && mtime.is_some() {
            return false;
        }
        self.last_mtime = mtime;
        let colors = std::fs::read_to_string(&self.path).map(|t| parse_colors(&t)).unwrap_or_default();
        if colors != self.theme.colors {
            self.theme.colors = colors;
            self.theme.radius = hypr_rounding();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_colors_toml() {
        let t = "accent = \"#7aa2f7\"\nbackground='#1a1b26'\n# x = \"#000000\"\nbad = \"#12\"\n";
        let c = parse_colors(t);
        assert_eq!(c.get("accent"), Some(&Color32::from_rgb(0x7a, 0xa2, 0xf7)));
        assert_eq!(c.get("background"), Some(&Color32::from_rgb(0x1a, 0x1b, 0x26)));
        assert_eq!(c.len(), 2);
    }
}
