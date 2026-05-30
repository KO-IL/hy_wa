use std::{collections::HashMap, path::PathBuf};

use crate::constants::DEFAULT_OUTPUT;

#[derive(Clone)]
pub struct EngineSettings {
    pub silent: bool,
    pub volume: Option<u32>,
    pub no_automute: bool,
    pub no_audio_processing: bool,
    pub fps: u32,
    pub scaling: String,
    pub clamping: String,
    pub assets_dir: Option<String>,
    pub disable_mouse: bool,
    pub disable_parallax: bool,
    pub no_fullscreen_pause: bool,
    pub fullscreen_pause_only_active: bool,
    pub fullscreen_pause_ignore_appids: Vec<String>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            silent: false,
            volume: None,
            no_automute: false,
            no_audio_processing: false,
            fps: 60,
            scaling: "default".to_string(),
            clamping: String::new(),
            assets_dir: None,
            disable_mouse: false,
            disable_parallax: false,
            no_fullscreen_pause: false,
            fullscreen_pause_only_active: false,
            fullscreen_pause_ignore_appids: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    pub output: String,
    pub scan_root: Option<String>,
    pub last_wallpaper: Option<String>,
    pub engine: EngineSettings,
    pub project_overrides: HashMap<String, HashMap<String, String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output: DEFAULT_OUTPUT.to_string(),
            scan_root: None,
            last_wallpaper: None,
            engine: EngineSettings::default(),
            project_overrides: HashMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaKind {
    Image,
    Video,
    Project,
    Other,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaKind::Image => "image",
            MediaKind::Video => "video",
            MediaKind::Project => "project",
            MediaKind::Other => "other",
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct WallpaperEntry {
    pub path: String,
    pub name: String,
    pub kind: MediaKind,
    pub thumb: Option<String>,
}

#[derive(Clone, Default)]
pub struct ProjectPropertyOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Default)]
pub struct ProjectProperty {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub value: String,
    pub min: Option<String>,
    pub max: Option<String>,
    pub step: Option<String>,
    pub options: Vec<ProjectPropertyOption>,
}

#[derive(Clone)]
pub struct AppState {
    pub root: PathBuf,
    pub engine_bin: String,
    pub resolved_engine_bin: String,
    pub engine_workdir: Option<String>,
    pub engine_ld_library_path: Option<String>,
    pub settings: Settings,
    pub wallpapers: Vec<WallpaperEntry>,
    pub project_overrides: HashMap<String, HashMap<String, String>>,
    pub active_engine_pid: Option<u32>,
}
