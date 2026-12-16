use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub launch_on_startup: bool,
    pub theme: ThemeMode,
    pub toast_duration_ms: u64,
    pub global_shortcut: String,
    pub enabled_slices: BTreeMap<String, bool>,
}

pub fn default_enabled_slices() -> BTreeMap<String, bool> {
    let keys = [
        // Mode 1: Convert
        "convert.png",
        "convert.jpg",
        "convert.webp",
        "convert.ico",
        "convert.pdf",
        "convert.txt",
        "convert.merge_pdf",
        "convert.extract_pages",
        // Mode 2: Tools
        "tools.compress",
        "tools.resize",
        "tools.rotate",
        "tools.strip_metadata",
        // Mode 3: Actions
        "actions.zip",
        "actions.copy_path",
        "actions.copy_image",
        "actions.copy_text",
        "actions.batch_rename",
        "actions.group_folder",
        "actions.set_wallpaper",
    ];

    keys.into_iter().map(|k| (k.to_string(), true)).collect()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            launch_on_startup: false,
            theme: ThemeMode::System,
            toast_duration_ms: 6000,
            global_shortcut: "Ctrl+Alt+Space".to_string(),
            enabled_slices: default_enabled_slices(),
        }
    }
}

/// Resolves `%APPDATA%\ExtWheel\config.json` on Windows, falling back to Tauri's config dir.
pub fn config_file_path(app: &AppHandle) -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("ExtWheel").join("config.json");
    }

    app.path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("config.json")
}

/// Loads persisted configuration from disk and ensures all known slice keys exist.
pub fn load_config(app: &AppHandle) -> AppConfig {
    let path = config_file_path(app);
    let mut cfg = match fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str::<AppConfig>(&contents).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    };

    let defaults = default_enabled_slices();
    cfg.enabled_slices.retain(|k, _| defaults.contains_key(k));
    for (k, v) in defaults {
        cfg.enabled_slices.entry(k).or_insert(v);
    }

    if cfg.global_shortcut.trim().is_empty() {
        cfg.global_shortcut = "Ctrl+Alt+Space".to_string();
    }

    cfg
}

/// Writes the configuration to `%APPDATA%\ExtWheel\config.json` atomically.
pub fn save_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let path = config_file_path(app);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {e}"))?;
    }

    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;

    fs::write(&path, json).map_err(|e| format!("Failed to write config file: {e}"))
}
