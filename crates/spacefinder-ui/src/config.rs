use crate::i18n::Language;
use crate::theme::{ColorMode, ThemeMode};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use spacefinder_core::SizeMode;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub color_mode: ColorMode,
    pub size_mode: SizeMode,
    pub show_free_space: bool,
    pub one_file_system: bool,
    pub show_sidebar: bool,
    #[serde(default)]
    pub language: Language,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            color_mode: ColorMode::Depth,
            size_mode: SizeMode::Allocated,
            show_free_space: true,
            one_file_system: true,
            show_sidebar: false,
            language: Language::Auto,
        }
    }
}

impl AppConfig {
    fn config_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("org", "spacefinder", "SpaceFinder")?;
        Some(dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
