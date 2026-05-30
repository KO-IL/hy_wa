use std::{
    collections::HashMap,
    fs::File,
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

use crate::{
    config::save_settings,
    constants::{DEFAULT_OUTPUT, SERVER_ADDR},
    model::{AppState, MediaKind, ProjectProperty},
    paths::canonicalize_directory,
    properties::list_project_properties,
    scanner::{classify_target, resolve_allowed_media_path, resolve_project_dir, scan_wallpapers},
    state_ops::apply_and_save,
    text::{json_escape, url_decode},
    wallpaper::apply_wallpaper,
};

const PAGE_HTML: &str = include_str!("page.html");

pub fn run_gui_server(shared: Arc<Mutex<AppState>>) -> std::io::Result<()> {
    let listener = TcpListener::bind(SERVER_ADDR)?;
    println!("wall-set GUI running at http://{SERVER_ADDR}");
    {
        let guard = shared.lock().unwrap();
        println!("scan root: {}", guard.root.display());
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    if let Err(err) = handle_connection(stream, shared) {
                        if !is_client_disconnect(&err) {
                            eprintln!("Request error: {err}");
                        }
                    }
                });
            }
            Err(err) => {
                eprintln!("Accept error: {err}");
            }
        }
    }
    Ok(())
}

fn is_client_disconnect(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::UnexpectedEof
    )
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Mutex<AppState>>) -> std::io::Result<()> {
    let mut buffer = [0_u8; 32 * 1024];
    let size = stream.read(&mut buffer)?;
    if size == 0 {
        return Ok(());
    }
    let request = String::from_utf8_lossy(&buffer[..size]);
    let mut first_line_parts = request.lines().next().unwrap_or("").split_whitespace();
    let method = first_line_parts.next().unwrap_or("");
    let target = first_line_parts.next().unwrap_or("/");
    if method != "GET" {
        return write_text_response(
            &mut stream,
            "405 Method Not Allowed",
            "Only GET is supported.",
        );
    }

    let (path, query) = split_target(target);
    let params = parse_query(query);

    match path {
        "/" => write_bytes_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            PAGE_HTML.as_bytes(),
        ),
        "/api/list" => {
            let body = {
                let guard = shared
                    .lock()
                    .map_err(|_| std::io::Error::other("state lock poisoned"))?;
                build_state_json(&guard)
            };
            write_text_response(&mut stream, "200 OK", &body)
        }
        "/api/refresh" => {
            let root = {
                let guard = shared
                    .lock()
                    .map_err(|_| std::io::Error::other("state lock poisoned"))?;
                guard.root.clone()
            };
            let wallpapers = scan_wallpapers(&root);
            let body = {
                let mut guard = shared
                    .lock()
                    .map_err(|_| std::io::Error::other("state lock poisoned"))?;
                if guard.root == root {
                    guard.wallpapers = wallpapers;
                }
                build_state_json(&guard)
            };
            write_text_response(&mut stream, "200 OK", &body)
        }
        "/api/set_output" => {
            let Some(output) = params.get("output") else {
                return write_text_response(&mut stream, "400 Bad Request", "Missing output.");
            };
            let mut guard = shared
                .lock()
                .map_err(|_| std::io::Error::other("state lock poisoned"))?;
            guard.settings.output = output.trim().to_string();
            if guard.settings.output.is_empty() {
                guard.settings.output = DEFAULT_OUTPUT.to_string();
            }
            let settings = guard.settings.clone();
            drop(guard);
            let _ = save_settings(&settings);
            write_text_response(
                &mut stream,
                "200 OK",
                &format!("输出已保存：{}", settings.output),
            )
        }
        "/api/set_root" => {
            let Some(root) = params.get("root") else {
                return write_text_response(&mut stream, "400 Bad Request", "Missing root.");
            };
            let canonical = match canonicalize_directory(root) {
                Ok(path) => path,
                Err(err) => {
                    return write_text_response(
                        &mut stream,
                        "400 Bad Request",
                        &format!("Invalid root directory: {err}"),
                    );
                }
            };
            let wallpapers = scan_wallpapers(&canonical);
            let mut guard = shared
                .lock()
                .map_err(|_| std::io::Error::other("state lock poisoned"))?;
            guard.root = canonical.clone();
            guard.settings.scan_root = Some(canonical.to_string_lossy().to_string());
            guard.wallpapers = wallpapers;
            let settings = guard.settings.clone();
            drop(guard);
            let _ = save_settings(&settings);
            write_text_response(
                &mut stream,
                "200 OK",
                &format!("扫描目录已保存：{}", canonical.display()),
            )
        }
        "/api/set_engine" => handle_set_engine(&mut stream, &shared, &params),
        "/api/apply" => {
            let Some(path_value) = params.get("path") else {
                return write_text_response(&mut stream, "400 Bad Request", "Missing path.");
            };
            let mut guard = shared
                .lock()
                .map_err(|_| std::io::Error::other("state lock poisoned"))?;
            let code = apply_and_save(&mut guard, path_value, true);
            if code == 0 {
                write_text_response(&mut stream, "200 OK", "壁纸已应用。")
            } else {
                write_text_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "壁纸应用失败，请检查终端日志。",
                )
            }
        }
        "/api/file" => {
            let Some(path_value) = params.get("path") else {
                return write_text_response(&mut stream, "400 Bad Request", "Missing path.");
            };
            let guard = shared
                .lock()
                .map_err(|_| std::io::Error::other("state lock poisoned"))?;
            serve_media_file(&mut stream, &guard, path_value)
        }
        "/api/properties" => handle_properties(&mut stream, &shared, &params),
        "/api/set_property" => handle_set_property(&mut stream, &shared, &params),
        "/api/volume" => handle_volume(&mut stream, &params),
        _ => write_text_response(&mut stream, "404 Not Found", "Not found."),
    }
}

fn build_state_json(state: &AppState) -> String {
    let mut body = String::new();
    body.push('{');
    body.push_str("\"root\":\"");
    body.push_str(&json_escape(&state.root.to_string_lossy()));
    body.push_str("\",\"output\":\"");
    body.push_str(&json_escape(&state.settings.output));
    body.push_str("\",\"engine\":");
    body.push_str(&build_engine_json(state));
    body.push_str(",\"last\":");
    match &state.settings.last_wallpaper {
        Some(last) => {
            body.push('"');
            body.push_str(&json_escape(last));
            body.push('"');
        }
        None => body.push_str("null"),
    }
    body.push_str(",\"items\":[");
    for (index, item) in state.wallpapers.iter().enumerate() {
        if index > 0 {
            body.push(',');
        }
        body.push('{');
        body.push_str("\"path\":\"");
        body.push_str(&json_escape(&item.path));
        body.push_str("\",\"name\":\"");
        body.push_str(&json_escape(&item.name));
        body.push_str("\",\"kind\":\"");
        body.push_str(item.kind.as_str());
        body.push_str("\",\"thumb\":");
        if let Some(thumb) = &item.thumb {
            body.push('"');
            body.push_str(&json_escape(thumb));
            body.push('"');
        } else {
            body.push_str("null");
        }
        body.push('}');
    }
    body.push_str("]}");
    body
}

fn build_engine_json(state: &AppState) -> String {
    let engine = &state.settings.engine;
    let mut body = String::new();
    body.push('{');
    body.push_str("\"silent\":");
    body.push_str(if engine.silent { "true" } else { "false" });
    body.push_str(",\"volume\":");
    if let Some(volume) = engine.volume {
        body.push_str(&volume.to_string());
    } else {
        body.push_str("null");
    }
    body.push_str(",\"noAutomute\":");
    body.push_str(if engine.no_automute { "true" } else { "false" });
    body.push_str(",\"noAudioProcessing\":");
    body.push_str(if engine.no_audio_processing {
        "true"
    } else {
        "false"
    });
    body.push_str(",\"fps\":");
    body.push_str(&engine.fps.to_string());
    body.push_str(",\"scaling\":\"");
    body.push_str(&json_escape(&engine.scaling));
    body.push_str("\",\"clamping\":\"");
    body.push_str(&json_escape(&engine.clamping));
    body.push_str("\",\"assetsDir\":");
    push_optional_json_string(&mut body, engine.assets_dir.as_deref());
    body.push_str(",\"disableMouse\":");
    body.push_str(if engine.disable_mouse {
        "true"
    } else {
        "false"
    });
    body.push_str(",\"disableParallax\":");
    body.push_str(if engine.disable_parallax {
        "true"
    } else {
        "false"
    });
    body.push_str(",\"noFullscreenPause\":");
    body.push_str(if engine.no_fullscreen_pause {
        "true"
    } else {
        "false"
    });
    body.push_str(",\"fullscreenPauseOnlyActive\":");
    body.push_str(if engine.fullscreen_pause_only_active {
        "true"
    } else {
        "false"
    });
    body.push_str(",\"fullscreenPauseIgnoreAppids\":[");
    for (index, appid) in engine.fullscreen_pause_ignore_appids.iter().enumerate() {
        if index > 0 {
            body.push(',');
        }
        body.push('"');
        body.push_str(&json_escape(appid));
        body.push('"');
    }
    body.push_str("]}");
    body
}

fn split_target(target: &str) -> (&str, &str) {
    match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    }
}

fn handle_properties(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<AppState>>,
    params: &HashMap<String, String>,
) -> io::Result<()> {
    let Some(path_value) = params.get("path") else {
        return write_text_response(stream, "400 Bad Request", "Missing path.");
    };

    let (state, allowed_string, kind, project_dir) = {
        let guard = shared
            .lock()
            .map_err(|_| io::Error::other("state lock poisoned"))?;
        let Some(allowed) = resolve_allowed_media_path(&guard.root, Path::new(path_value)) else {
            return write_text_response(stream, "400 Bad Request", "Unsupported path.");
        };
        let allowed_string = allowed.to_string_lossy().to_string();
        let kind = classify_target(&allowed);
        let project_dir = resolve_project_dir(&allowed).unwrap_or_else(|| allowed_string.clone());
        (guard.clone(), allowed_string, kind, project_dir)
    };
    let properties = if kind == MediaKind::Project {
        list_project_properties(&state, &allowed_string)?
    } else {
        Vec::new()
    };

    let body = build_properties_json(&allowed_string, &project_dir, kind, &properties);
    write_text_response(stream, "200 OK", &body)
}

fn handle_set_property(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<AppState>>,
    params: &HashMap<String, String>,
) -> io::Result<()> {
    let Some(path_value) = params.get("path") else {
        return write_text_response(stream, "400 Bad Request", "Missing path.");
    };
    let Some(key) = params.get("key") else {
        return write_text_response(stream, "400 Bad Request", "Missing key.");
    };
    let Some(value) = params.get("value") else {
        return write_text_response(stream, "400 Bad Request", "Missing value.");
    };

    let mut guard = shared
        .lock()
        .map_err(|_| io::Error::other("state lock poisoned"))?;
    let Some(allowed) = resolve_allowed_media_path(&guard.root, Path::new(path_value)) else {
        return write_text_response(stream, "400 Bad Request", "Unsupported path.");
    };
    if classify_target(&allowed) != MediaKind::Project {
        return write_text_response(
            stream,
            "400 Bad Request",
            "Properties are only available for Wallpaper Engine projects.",
        );
    }

    let Some(project_dir) = resolve_project_dir(&allowed) else {
        return write_text_response(stream, "400 Bad Request", "Invalid project path.");
    };

    guard
        .project_overrides
        .entry(project_dir.clone())
        .or_default()
        .insert(key.clone(), value.clone());
    guard
        .settings
        .project_overrides
        .entry(project_dir.clone())
        .or_default()
        .insert(key.clone(), value.clone());
    let settings = guard.settings.clone();

    if let Some(last) = guard.settings.last_wallpaper.clone() {
        let last_project = resolve_project_dir(Path::new(&last)).unwrap_or(last);
        if last_project == project_dir {
            let _ = apply_wallpaper(&mut guard, &project_dir);
        }
    }

    let state = guard.clone();
    drop(guard);
    let _ = save_settings(&settings);
    let properties = list_project_properties(&state, &project_dir)?;
    let body = build_properties_json(&project_dir, &project_dir, MediaKind::Project, &properties);
    write_text_response(stream, "200 OK", &body)
}

fn handle_set_engine(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<AppState>>,
    params: &HashMap<String, String>,
) -> io::Result<()> {
    let fps = params
        .get("fps")
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(60);
    let volume = params.get("volume").and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            trimmed.parse::<u32>().ok()
        }
    });
    let scaling = params
        .get("scaling")
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "default".to_string());
    if !matches!(
        scaling.as_str(),
        "" | "default" | "stretch" | "fit" | "fill"
    ) {
        return write_text_response(stream, "400 Bad Request", "Invalid scaling mode.");
    }
    let clamping = params
        .get("clamping")
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(clamping.as_str(), "" | "clamp" | "border" | "repeat") {
        return write_text_response(stream, "400 Bad Request", "Invalid clamping mode.");
    }
    let assets_dir = params
        .get("assets_dir")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let ignore_appids = params
        .get("ignore_appids")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut guard = shared
        .lock()
        .map_err(|_| io::Error::other("state lock poisoned"))?;
    guard.settings.engine.silent = param_flag(params, "silent");
    guard.settings.engine.volume = volume;
    guard.settings.engine.no_automute = param_flag(params, "no_automute");
    guard.settings.engine.no_audio_processing = param_flag(params, "no_audio_processing");
    guard.settings.engine.fps = fps;
    guard.settings.engine.scaling = if scaling.is_empty() {
        "default".to_string()
    } else {
        scaling
    };
    guard.settings.engine.clamping = clamping;
    guard.settings.engine.assets_dir = assets_dir;
    guard.settings.engine.disable_mouse = param_flag(params, "disable_mouse");
    guard.settings.engine.disable_parallax = param_flag(params, "disable_parallax");
    guard.settings.engine.no_fullscreen_pause = param_flag(params, "no_fullscreen_pause");
    guard.settings.engine.fullscreen_pause_only_active =
        param_flag(params, "fullscreen_pause_only_active");
    guard.settings.engine.fullscreen_pause_ignore_appids = ignore_appids;
    if let Some(last) = guard.settings.last_wallpaper.clone() {
        if !matches!(classify_target(Path::new(&last)), MediaKind::Image) {
            let _ = apply_wallpaper(&mut guard, &last);
        }
    }
    let settings = guard.settings.clone();
    drop(guard);
    let _ = save_settings(&settings);

    write_text_response(stream, "200 OK", "引擎选项已保存。")
}

fn build_properties_json(
    path: &str,
    project_dir: &str,
    kind: MediaKind,
    properties: &[ProjectProperty],
) -> String {
    let mut body = String::new();
    body.push('{');
    body.push_str("\"path\":\"");
    body.push_str(&json_escape(path));
    body.push_str("\",\"projectDir\":\"");
    body.push_str(&json_escape(project_dir));
    body.push_str("\",\"kind\":\"");
    body.push_str(kind.as_str());
    body.push_str("\",\"properties\":[");
    for (index, property) in properties.iter().enumerate() {
        if index > 0 {
            body.push(',');
        }
        body.push('{');
        body.push_str("\"key\":\"");
        body.push_str(&json_escape(&property.key));
        body.push_str("\",\"label\":\"");
        body.push_str(&json_escape(&property.label));
        body.push_str("\",\"kind\":\"");
        body.push_str(&json_escape(&property.kind));
        body.push_str("\",\"value\":\"");
        body.push_str(&json_escape(&property.value));
        body.push_str("\",\"min\":");
        push_optional_json_string(&mut body, property.min.as_deref());
        body.push_str(",\"max\":");
        push_optional_json_string(&mut body, property.max.as_deref());
        body.push_str(",\"step\":");
        push_optional_json_string(&mut body, property.step.as_deref());
        body.push_str(",\"options\":[");
        for (option_index, option) in property.options.iter().enumerate() {
            if option_index > 0 {
                body.push(',');
            }
            body.push('{');
            body.push_str("\"value\":\"");
            body.push_str(&json_escape(&option.value));
            body.push_str("\",\"label\":\"");
            body.push_str(&json_escape(&option.label));
            body.push_str("\"}");
        }
        body.push_str("]}");
    }
    body.push_str("]}");
    body
}

fn push_optional_json_string(body: &mut String, value: Option<&str>) {
    if let Some(value) = value {
        body.push('"');
        body.push_str(&json_escape(value));
        body.push('"');
    } else {
        body.push_str("null");
    }
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut params = HashMap::new();
    for pair in query.split('&').filter(|segment| !segment.is_empty()) {
        let (raw_key, raw_value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let key = url_decode(raw_key);
        let value = url_decode(raw_value);
        params.insert(key, value);
    }
    params
}

fn param_flag(params: &HashMap<String, String>, key: &str) -> bool {
    params
        .get(key)
        .map(|value| matches!(value.trim(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

fn serve_media_file(
    stream: &mut TcpStream,
    state: &AppState,
    raw_path: &str,
) -> std::io::Result<()> {
    let path = PathBuf::from(raw_path);
    let Some(path) = resolve_allowed_media_path(&state.root, &path) else {
        return write_text_response(stream, "403 Forbidden", "Path outside scan root.");
    };

    let mut file = match File::open(&path) {
        Ok(file) => file,
        Err(_) => return write_text_response(stream, "404 Not Found", "File not found."),
    };
    let metadata = match file.metadata() {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return write_text_response(stream, "404 Not Found", "File not found."),
        Err(err) => return Err(err),
    };
    let content_type = mime_from_path(&path);
    write_stream_response(stream, "200 OK", content_type, metadata.len(), &mut file)
}

fn mime_from_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "m4v" => "video/x-m4v",
        _ => "application/octet-stream",
    }
}

fn write_text_response(stream: &mut TcpStream, status: &str, body: &str) -> std::io::Result<()> {
    write_bytes_response(stream, status, "text/plain; charset=utf-8", body.as_bytes())
}

fn write_bytes_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes())?;
    stream.write_all(body)?;
    Ok(())
}

fn write_stream_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    content_length: u64,
    body: &mut File,
) -> std::io::Result<()> {
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {content_length}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(headers.as_bytes())?;
    io::copy(body, stream)?;
    Ok(())
}

fn handle_volume(stream: &mut TcpStream, params: &HashMap<String, String>) -> std::io::Result<()> {
    if let Some(volume_str) = params.get("volume") {
        let volume: u32 = match volume_str.parse() {
            Ok(v) => v,
            Err(_) => {
                return write_text_response(stream, "400 Bad Request", "Invalid volume value.")
            }
        };
        let output = std::process::Command::new("wpctl")
            .args([
                "set-volume",
                "-l",
                "50.0",
                "@DEFAULT_AUDIO_SINK@",
                &format!("{}%", volume),
            ])
            .output();
        match output {
            Ok(out) if out.status.success() => {
                write_text_response(stream, "200 OK", &format!("Volume set to {}%", volume))
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                write_text_response(
                    stream,
                    "500 Internal Server Error",
                    &format!("wpctl error: {}", stderr),
                )
            }
            Err(_) => {
                write_text_response(stream, "500 Internal Server Error", "Failed to run wpctl.")
            }
        }
    } else {
        let output = std::process::Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output();
        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let volume = stdout
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.trim_end_matches('.').parse::<f32>().ok())
                    .map(|v| (v * 100.0) as u32)
                    .unwrap_or(100);
                let body = format!(r#"{{"volume":{}}}"#, volume);
                write_text_response(stream, "200 OK", &body)
            }
            Ok(_) => {
                write_text_response(stream, "500 Internal Server Error", "Failed to get volume.")
            }
            Err(_) => {
                write_text_response(stream, "500 Internal Server Error", "Failed to run wpctl.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_query;

    #[test]
    fn parse_query_decodes_percent_and_plus() {
        let params = parse_query("path=%2Ftmp%2Fdemo+wallpaper.png&output=DP-3");
        assert_eq!(
            params.get("path").map(String::as_str),
            Some("/tmp/demo wallpaper.png")
        );
        assert_eq!(params.get("output").map(String::as_str), Some("DP-3"));
    }
}
