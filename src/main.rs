#[path = "app/config.rs"]
mod config;
#[path = "app/constants.rs"]
mod constants;
#[path = "app/instance.rs"]
mod instance;
#[path = "app/model.rs"]
mod model;
#[path = "fs/paths.rs"]
mod paths;
#[path = "engine/properties.rs"]
mod properties;
#[path = "fs/scanner.rs"]
mod scanner;
#[path = "app/state_ops.rs"]
mod state_ops;
#[path = "util/text.rs"]
mod text;
#[path = "engine/wallpaper.rs"]
mod wallpaper;
#[path = "gui/web.rs"]
mod web;

use std::{env, thread, time::Duration};

use config::load_settings;
use constants::{DEFAULT_ENGINE_BIN, DEFAULT_OUTPUT};
use instance::acquire_gui_instance_lock;
use model::AppState;
use paths::resolve_scan_root;
use scanner::scan_wallpapers;
use state_ops::{apply_and_save, restore_last_wallpaper};
use wallpaper::prepare_engine_launch;
use web::run_gui_server;

#[derive(Debug, Eq, PartialEq)]
enum RunMode {
    Gui,
    Restore,
    Apply(String),
    Help,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mode = match parse_run_mode(&args) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!("{message}\n");
            print_usage();
            std::process::exit(2);
        }
    };

    if mode == RunMode::Help {
        print_usage();
        return;
    }

    let engine_bin =
        env::var("LINUX_WALLPAPERENGINE_BIN").unwrap_or_else(|_| DEFAULT_ENGINE_BIN.to_string());
    let (resolved_engine_bin, engine_workdir, engine_ld_library_path) =
        prepare_engine_launch(&engine_bin);
    let mut settings = load_settings();
    let root = resolve_scan_root(&settings);
    settings.scan_root = Some(root.to_string_lossy().to_string());
    if settings.output.trim().is_empty() {
        settings.output = DEFAULT_OUTPUT.to_string();
    }

    let mut state = AppState {
        root,
        engine_bin,
        resolved_engine_bin,
        engine_workdir,
        engine_ld_library_path,
        project_overrides: settings.project_overrides.clone(),
        settings,
        wallpapers: Vec::new(),
        active_engine_pid: None,
    };

    if mode == RunMode::Restore {
        restore_last_wallpaper(&mut state);
        std::process::exit(0);
    }

    if let RunMode::Apply(path) = mode {
        println!("Apply mode: {path}");
        println!("To restore the saved wallpaper, run: cargo run -- restore");
        println!("For web GUI, run: cargo run");
        let code = apply_and_save(&mut state, &path, false);
        std::process::exit(code);
    }

    let _gui_instance_guard = match acquire_gui_instance_lock() {
        Ok(guard) => guard,
        Err(err) => {
            eprintln!("Failed to start GUI server: {err}");
            std::process::exit(1);
        }
    };

    restore_last_wallpaper(&mut state);
    state.wallpapers = scan_wallpapers(&state.root);

    let shared = std::sync::Arc::new(std::sync::Mutex::new(state));

    let shared_for_bg = std::sync::Arc::clone(&shared);
    thread::spawn(move || {
        const SCAN_INTERVAL: Duration = Duration::from_secs(120);
        loop {
            thread::sleep(SCAN_INTERVAL);
            let root = {
                let guard = shared_for_bg.lock().unwrap();
                guard.root.clone()
            };
            let wallpapers = scan_wallpapers(&root);
            let mut guard = shared_for_bg.lock().unwrap();
            if guard.root == root && guard.wallpapers != wallpapers {
                guard.wallpapers = wallpapers;
            }
        }
    });

    if let Err(err) = run_gui_server(shared) {
        eprintln!("Failed to start GUI server: {err}");
        std::process::exit(1);
    }
}

fn parse_run_mode(args: &[String]) -> Result<RunMode, String> {
    match args {
        [] => Ok(RunMode::Gui),
        [arg] if arg == "gui" || arg == "--gui" => Ok(RunMode::Gui),
        [arg] if arg == "restore" || arg == "--restore" => Ok(RunMode::Restore),
        [arg] if arg == "help" || arg == "--help" || arg == "-h" => Ok(RunMode::Help),
        [arg] if arg == "apply" || arg == "--apply" => Err("Missing path for apply.".to_string()),
        [arg] if arg.starts_with('-') => Err(format!("Unknown option: {arg}")),
        [arg] => Ok(RunMode::Apply(arg.clone())),
        [cmd, path] if cmd == "apply" || cmd == "--apply" => Ok(RunMode::Apply(path.clone())),
        [cmd, ..] if cmd.starts_with('-') => Err(format!("Unknown option: {cmd}")),
        _ => Err("Too many arguments.".to_string()),
    }
}

fn print_usage() {
    eprintln!(
        "Usage:\n  wall-set [gui|--gui]\n  wall-set restore|--restore\n  wall-set apply <path>\n  wall-set <path>\n  wall-set --help"
    );
}

#[cfg(test)]
mod tests {
    use super::{parse_run_mode, RunMode};

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parse_run_mode_handles_help_without_applying() {
        assert_eq!(parse_run_mode(&args(&["--help"])), Ok(RunMode::Help));
        assert_eq!(parse_run_mode(&args(&["-h"])), Ok(RunMode::Help));
    }

    #[test]
    fn parse_run_mode_rejects_unknown_options() {
        assert!(parse_run_mode(&args(&["--bad-option"])).is_err());
    }

    #[test]
    fn parse_run_mode_keeps_legacy_apply_path() {
        assert_eq!(
            parse_run_mode(&args(&["/tmp/demo.png"])),
            Ok(RunMode::Apply("/tmp/demo.png".to_string()))
        );
        assert_eq!(
            parse_run_mode(&args(&["apply", "/tmp/demo.png"])),
            Ok(RunMode::Apply("/tmp/demo.png".to_string()))
        );
    }
}
