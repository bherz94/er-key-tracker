//! Overlay settings, saved as `er_key_tracker.toml` next to the DLL.

use er_tracker_core::SpoilerLevel;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CompactStyle {
    /// L1: every key item as an icon, 4 across.
    #[serde(alias = "grid")]
    Tower,
    /// L2: missing items with icon and name; found ones shrink to a strip.
    #[serde(alias = "rail")]
    Needed,
    /// L3: each gate with the items it needs, then runes and other keys.
    #[default]
    Gates,
    /// One line of status, with a popup when a key item is picked up.
    Pill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Spoilers {
    Logic,
    #[default]
    Hints,
    Full,
}

impl Spoilers {
    pub fn level(self) -> SpoilerLevel {
        match self {
            Spoilers::Logic => SpoilerLevel::LogicOnly,
            Spoilers::Hints => SpoilerLevel::AreaHints,
            Spoilers::Full => SpoilerLevel::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Hidden,
    #[default]
    Compact,
    Expanded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub compact_style: CompactStyle,
    pub spoilers: Spoilers,

    pub show_runes: bool,
    pub show_key_items: bool,
    pub show_dlc: bool,
    pub show_gates: bool,
    pub pickup_toasts: bool,
    /// Colour items you can reach but don't own yet, and say what blocks the rest.
    /// Off: an item is just owned or not; gates still show access.
    pub show_reachable: bool,

    pub scale: f32,
    pub opacity: f32,

    /// Hotkey names as imgui knows them: F1 to F12.
    pub key_toggle: String,
    pub key_expand: String,
    pub key_interact: String,
    pub key_settings: String,

    /// Serve the tracker as a web page on this PC (second monitor, OBS browser source).
    pub popout: bool,
    pub popout_port: u16,

    /// Folder holding EldenRingRandomizer.exe. Empty: the folder above this DLL's folder.
    pub randomizer_dir: String,
    /// A specific spoiler log. Empty: the newest one in `spoiler_logs`.
    pub spoiler_log: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::Compact,
            compact_style: CompactStyle::Gates,
            spoilers: Spoilers::Hints,
            show_runes: true,
            show_key_items: true,
            show_dlc: true,
            show_gates: true,
            pickup_toasts: true,
            show_reachable: false,
            scale: 1.0,
            opacity: 0.88,
            key_toggle: "F9".into(),
            key_expand: "F10".into(),
            key_interact: "F8".into(),
            key_settings: "F7".into(),
            popout: true,
            popout_port: 7878,
            randomizer_dir: String::new(),
            spoiler_log: String::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Ok(s) = toml::to_string_pretty(self) {
            let _ = std::fs::write(path, s);
        }
    }

    pub fn randomizer_dir(&self, dll_dir: &Path) -> PathBuf {
        if self.randomizer_dir.trim().is_empty() {
            // Default install: <randomizer>/dll/er_key_tracker.dll
            dll_dir.parent().unwrap_or(dll_dir).to_path_buf()
        } else {
            PathBuf::from(self.randomizer_dir.trim())
        }
    }
}
