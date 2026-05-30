use std::{env, fs, path::PathBuf};

use crate::{
    constants::CONFIG_RELATIVE_PATH,
    model::Settings,
    text::{url_decode, url_encode},
};

pub fn save_settings(settings: &Settings) -> std::io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut body = String::new();
    body.push_str("output=");
    body.push_str(&url_encode(&settings.output));
    body.push('\n');
    body.push_str("root=");
    if let Some(root) = &settings.scan_root {
        body.push_str(&url_encode(root));
    }
    body.push('\n');
    body.push_str("last=");
    if let Some(last) = &settings.last_wallpaper {
        body.push_str(&url_encode(last));
    }
    body.push('\n');
    body.push_str("engine.silent=");
    body.push_str(if settings.engine.silent { "1" } else { "0" });
    body.push('\n');
    body.push_str("engine.volume=");
    if let Some(volume) = settings.engine.volume {
        body.push_str(&volume.to_string());
    }
    body.push('\n');
    body.push_str("engine.noautomute=");
    body.push_str(if settings.engine.no_automute {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    body.push_str("engine.no_audio_processing=");
    body.push_str(if settings.engine.no_audio_processing {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    body.push_str("engine.fps=");
    body.push_str(&settings.engine.fps.to_string());
    body.push('\n');
    body.push_str("engine.scaling=");
    body.push_str(&url_encode(&settings.engine.scaling));
    body.push('\n');
    body.push_str("engine.clamping=");
    body.push_str(&url_encode(&settings.engine.clamping));
    body.push('\n');
    body.push_str("engine.assets_dir=");
    if let Some(path) = &settings.engine.assets_dir {
        body.push_str(&url_encode(path));
    }
    body.push('\n');
    body.push_str("engine.disable_mouse=");
    body.push_str(if settings.engine.disable_mouse {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    body.push_str("engine.disable_parallax=");
    body.push_str(if settings.engine.disable_parallax {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    body.push_str("engine.no_fullscreen_pause=");
    body.push_str(if settings.engine.no_fullscreen_pause {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    body.push_str("engine.fullscreen_pause_only_active=");
    body.push_str(if settings.engine.fullscreen_pause_only_active {
        "1"
    } else {
        "0"
    });
    body.push('\n');
    for appid in &settings.engine.fullscreen_pause_ignore_appids {
        body.push_str("engine.fullscreen_pause_ignore_appid=");
        body.push_str(&url_encode(appid));
        body.push('\n');
    }
    let mut projects: Vec<_> = settings.project_overrides.iter().collect();
    projects.sort_unstable_by(|left, right| left.0.cmp(right.0));
    for (project, values) in projects {
        let mut entries: Vec<_> = values.iter().collect();
        entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
        for (key, value) in entries {
            body.push_str("prop=");
            body.push_str(&url_encode(project));
            body.push('\t');
            body.push_str(&url_encode(key));
            body.push('\t');
            body.push_str(&url_encode(value));
            body.push('\n');
        }
    }
    let temp_path = path.with_extension("tmp");
    fs::write(&temp_path, body)?;
    fs::rename(temp_path, path)
}

pub fn load_settings() -> Settings {
    let mut settings = Settings::default();
    let path = config_path();
    let Ok(body) = fs::read_to_string(path) else {
        return settings;
    };

    for line in body.lines() {
        if let Some(value) = line.strip_prefix("output=") {
            settings.output = url_decode(value);
        } else if let Some(value) = line.strip_prefix("root=") {
            let decoded = url_decode(value);
            if !decoded.is_empty() {
                settings.scan_root = Some(decoded);
            }
        } else if let Some(value) = line.strip_prefix("last=") {
            let decoded = url_decode(value);
            if !decoded.is_empty() {
                settings.last_wallpaper = Some(decoded);
            }
        } else if let Some(value) = line.strip_prefix("engine.silent=") {
            settings.engine.silent = matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.volume=") {
            settings.engine.volume = value.trim().parse::<u32>().ok();
        } else if let Some(value) = line.strip_prefix("engine.noautomute=") {
            settings.engine.no_automute = matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.no_audio_processing=") {
            settings.engine.no_audio_processing =
                matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.fps=") {
            if let Ok(fps) = value.trim().parse::<u32>() {
                if fps > 0 {
                    settings.engine.fps = fps;
                }
            }
        } else if let Some(value) = line.strip_prefix("engine.scaling=") {
            settings.engine.scaling = url_decode(value);
        } else if let Some(value) = line.strip_prefix("engine.clamping=") {
            settings.engine.clamping = url_decode(value);
        } else if let Some(value) = line.strip_prefix("engine.assets_dir=") {
            let decoded = url_decode(value);
            if !decoded.is_empty() {
                settings.engine.assets_dir = Some(decoded);
            }
        } else if let Some(value) = line.strip_prefix("engine.disable_mouse=") {
            settings.engine.disable_mouse = matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.disable_parallax=") {
            settings.engine.disable_parallax = matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.no_fullscreen_pause=") {
            settings.engine.no_fullscreen_pause =
                matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.fullscreen_pause_only_active=") {
            settings.engine.fullscreen_pause_only_active =
                matches!(value.trim(), "1" | "true" | "yes" | "on");
        } else if let Some(value) = line.strip_prefix("engine.fullscreen_pause_ignore_appid=") {
            let decoded = url_decode(value);
            if !decoded.is_empty() {
                settings.engine.fullscreen_pause_ignore_appids.push(decoded);
            }
        } else if let Some(value) = line.strip_prefix("prop=") {
            let mut parts = value.splitn(3, '\t');
            let Some(project) = parts.next() else {
                continue;
            };
            let Some(key) = parts.next() else {
                continue;
            };
            let Some(raw_value) = parts.next() else {
                continue;
            };

            let project = url_decode(project);
            let key = url_decode(key);
            let raw_value = url_decode(raw_value);
            if project.is_empty() || key.is_empty() {
                continue;
            }

            settings
                .project_overrides
                .entry(project)
                .or_default()
                .insert(key, raw_value);
        }
    }
    settings
}

fn config_path() -> PathBuf {
    if let Ok(xdg_config) = env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg_config).join(CONFIG_RELATIVE_PATH);
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join(CONFIG_RELATIVE_PATH);
    }
    PathBuf::from(".wall-set-settings.conf")
}

#[cfg(test)]
mod tests {
    use super::load_settings;
    use std::{
        fs, process,
        sync::{Mutex, OnceLock},
        time::{SystemTime, UNIX_EPOCH},
    };

    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    #[test]
    fn load_settings_reads_project_overrides() {
        let _guard = env_lock().lock().unwrap();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("wall-set-config-{}-{stamp}", process::id()));
        fs::create_dir_all(&root).unwrap();
        let config_dir = root.join("wall-set");
        fs::create_dir_all(&config_dir).unwrap();
        let config_path = config_dir.join("settings.conf");
        fs::write(
            &config_path,
            "output=DP-3\nroot=%2Ftmp\nlast=%2Ftmp%2Fdemo\nprop=%2Ftmp%2Fdemo\tgod_rays\t0\nprop=%2Ftmp%2Fdemo\taccent\t0.1%2C%200.2%2C%200.3\n",
        )
        .unwrap();

        std::env::set_var("XDG_CONFIG_HOME", &root);
        let settings = load_settings();

        assert_eq!(settings.project_overrides["/tmp/demo"]["god_rays"], "0");
        assert_eq!(
            settings.project_overrides["/tmp/demo"]["accent"],
            "0.1, 0.2, 0.3"
        );

        std::env::remove_var("XDG_CONFIG_HOME");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn load_settings_reads_engine_options() {
        let _guard = env_lock().lock().unwrap();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("wall-set-engine-config-{}-{stamp}", process::id()));
        fs::create_dir_all(&root).unwrap();
        let config_dir = root.join("wall-set");
        fs::create_dir_all(&config_dir).unwrap();
        let config_path = config_dir.join("settings.conf");
        fs::write(
            &config_path,
            "engine.silent=1\nengine.volume=28\nengine.noautomute=1\nengine.no_audio_processing=1\nengine.fps=45\nengine.scaling=fill\nengine.clamping=repeat\nengine.assets_dir=%2Ftmp%2Fassets\nengine.disable_mouse=1\nengine.disable_parallax=1\nengine.no_fullscreen_pause=1\nengine.fullscreen_pause_only_active=1\nengine.fullscreen_pause_ignore_appid=steam\nengine.fullscreen_pause_ignore_appid=mpv\n",
        )
        .unwrap();

        std::env::set_var("XDG_CONFIG_HOME", &root);
        let settings = load_settings();

        assert!(settings.engine.silent);
        assert_eq!(settings.engine.volume, Some(28));
        assert!(settings.engine.no_automute);
        assert!(settings.engine.no_audio_processing);
        assert_eq!(settings.engine.fps, 45);
        assert_eq!(settings.engine.scaling, "fill");
        assert_eq!(settings.engine.clamping, "repeat");
        assert_eq!(settings.engine.assets_dir.as_deref(), Some("/tmp/assets"));
        assert!(settings.engine.disable_mouse);
        assert!(settings.engine.disable_parallax);
        assert!(settings.engine.no_fullscreen_pause);
        assert!(settings.engine.fullscreen_pause_only_active);
        assert_eq!(
            settings.engine.fullscreen_pause_ignore_appids,
            vec!["steam".to_string(), "mpv".to_string()]
        );

        std::env::remove_var("XDG_CONFIG_HOME");
        fs::remove_dir_all(root).unwrap();
    }
}
