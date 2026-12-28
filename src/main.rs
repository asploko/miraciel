#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assoc;
mod batch;
mod editor;
mod library;
mod metadata;
mod ops;
mod state;
mod thumbs;

use batch::{run_batch, BatchRequest};
use editor::{
    auto_enhance_recipe, copy_edited_to_clipboard, estimate_export_size, export_edited,
    quick_rotate_file, EditRecipe, ExportOptions,
};
use library::{build_folder_tree, is_image_path, scan_directory, scan_special};
use metadata::inspect_image;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use state::{normalize_display_path, AppState};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use thumbs::get_or_create_thumbnail;
use wry::http::{Response, StatusCode};
use wry::{DragDropEvent, WebContext, WebViewBuilder};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const STYLES_CSS: &str = include_str!("../ui/styles.css");
const APP_JS: &str = include_str!("../ui/app.js");
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

fn load_window_icon() -> Option<tao::window::Icon> {
    let img = image::load_from_memory(LOGO_PNG).ok()?;
    let resized = img
        .resize_exact(128, 128, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    tao::window::Icon::from_rgba(resized.into_raw(), 128, 128).ok()
}

enum UserEvent {
    EvalScript(String),
    ApplyTheme(String),
    WinMinimize,
    WinToggleMaximize,
    WinClose,
    WinDrag,
}

#[derive(Debug, Deserialize)]
struct IpcEnvelope {
    id: u64,
    cmd: String,
    #[serde(default)]
    payload: Value,
}

#[derive(Debug, Serialize)]
struct IpcResponse {
    id: u64,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn apply_dwm_theme(hwnd_val: isize, dark: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        };
        let hwnd = HWND(hwnd_val as *mut _);
        let dark_flag: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_flag as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        let corner_pref: u32 = DWMWCP_ROUND.0 as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        // COLORREF is 0x00BBGGRR
        let caption_color: u32 = if dark { 0x000C0A0A } else { 0x00F7F5F5 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption_color as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let border_color: u32 = if dark { 0x00282828 } else { 0x00D8D8D8 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
    #[cfg(not(windows))]
    let _ = (hwnd_val, dark);
}

fn get_window_hwnd(window: &tao::window::Window) -> isize {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        window.hwnd() as isize
    }
    #[cfg(not(windows))]
    {
        0
    }
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("tif") | Some("tiff") => "image/tiff",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn extract_query_param(uri: &str, key: &str) -> Option<String> {
    let query = uri.split_once('?')?.1;
    let needle = format!("{key}=");
    for pair in query.split('&') {
        if let Some(raw_val) = pair.strip_prefix(&needle) {
            let decoded = percent_decode_str(raw_val).decode_utf8_lossy().to_string();
            return Some(decoded);
        }
    }
    None
}

fn response_bytes(status: StatusCode, content_type: &str, body: Vec<u8>, cache: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", cache)
        .header("Access-Control-Allow-Origin", "*")
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn js_escape_json(val: &Value) -> String {
    serde_json::to_string(val).unwrap_or_else(|_| "null".to_string())
}

fn emit_event(proxy: &tao::event_loop::EventLoopProxy<UserEvent>, name: &str, payload: &Value) {
    let name_json = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".to_string());
    let payload_json = js_escape_json(payload);
    let script = format!("window.__miracielEvent && window.__miracielEvent({name_json}, {payload_json});");
    let _ = proxy.send_event(UserEvent::EvalScript(script));
}

fn send_ipc_response(proxy: &tao::event_loop::EventLoopProxy<UserEvent>, resp: &IpcResponse) {
    let json = serde_json::to_string(resp).unwrap_or_else(|_| "{}".to_string());
    let script = format!("window.__miracielResolve && window.__miracielResolve({json});");
    let _ = proxy.send_event(UserEvent::EvalScript(script));
}

fn build_launch_payload(raw_target: Option<String>, st: &AppState) -> Value {
    let Some(target) = raw_target else {
        return Value::Null;
    };
    let canonical = fs::canonicalize(&target).unwrap_or_else(|_| PathBuf::from(&target));
    let clean_path = normalize_display_path(&canonical);
    let p = Path::new(&clean_path);

    if p.is_dir() {
        return json!({
            "kind": "folder",
            "path": clean_path,
        });
    }
    if p.is_file() {
        let meta = fs::metadata(p).ok();
        let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified_ms = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let dims = image::image_dimensions(p).ok();
        let folder = p.parent().map(normalize_display_path).unwrap_or_default();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        return json!({
            "kind": "file",
            "path": clean_path,
            "folder": folder,
            "name": name,
            "ext": ext,
            "size_bytes": size_bytes,
            "modified_ms": modified_ms,
            "date_group": "",
            "width": dims.map(|d| d.0),
            "height": dims.map(|d| d.1),
            "is_favorite": st.is_favorite(p),
            "has_recipe": st.has_recipe(p),
        });
    }
    Value::Null
}

fn handle_command(
    cmd: &str,
    payload: Value,
    state: &Arc<Mutex<AppState>>,
    proxy: &tao::event_loop::EventLoopProxy<UserEvent>,
    launch_target: Option<String>,
) -> Result<Value, String> {
    match cmd {
        "get_init" => {
            let st = state.lock().map_err(|_| "Estado indisponível".to_string())?.clone();
            let launch = build_launch_payload(launch_target, &st);
            let default_app = assoc::get_default_app_status();
            Ok(json!({
                "roots": st.roots,
                "theme": st.theme,
                "thumb_size": st.thumb_size,
                "sort_by": st.sort_by,
                "view_mode": st.view_mode,
                "favorites_count": st.favorites.len(),
                "edited_count": st.recipes.len(),
                "default_app": default_app,
                "launch": launch,
            }))
        }
        "get_default_app_status" => {
            serde_json::to_value(assoc::get_default_app_status()).map_err(|e| e.to_string())
        }
        "register_default_app" => {
            let st = assoc::register_as_default_app()?;
            serde_json::to_value(st).map_err(|e| e.to_string())
        }
        "open_default_apps_settings" => {
            assoc::open_windows_default_apps()?;
            Ok(json!({ "ok": true }))
        }
        "win_minimize" => {
            let _ = proxy.send_event(UserEvent::WinMinimize);
            Ok(json!({ "ok": true }))
        }
        "win_toggle_maximize" => {
            let _ = proxy.send_event(UserEvent::WinToggleMaximize);
            Ok(json!({ "ok": true }))
        }
        "win_close" => {
            let _ = proxy.send_event(UserEvent::WinClose);
            Ok(json!({ "ok": true }))
        }
        "win_drag" => {
            let _ = proxy.send_event(UserEvent::WinDrag);
            Ok(json!({ "ok": true }))
        }
        "quick_rotate" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let clockwise = payload.get("clockwise").and_then(|v| v.as_bool()).unwrap_or(true);
            let (width, height, modified_ms) = quick_rotate_file(Path::new(path_str), clockwise)?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            if st.has_recipe(Path::new(path_str)) {
                st.set_recipe(Path::new(path_str), EditRecipe::default());
                let _ = st.save();
            }
            Ok(json!({
                "width": width,
                "height": height,
                "modified_ms": modified_ms,
                "edited_count": st.recipes.len(),
            }))
        }
        "refresh_tree" => {
            let roots = state.lock().map_err(|_| "Estado indisponível".to_string())?.roots.clone();
            let tree = build_folder_tree(&roots, 2);
            Ok(json!({ "roots": roots, "tree": tree }))
        }
        "scan_folder" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recursive = payload.get("recursive").and_then(|v| v.as_bool()).unwrap_or(false);
            let sort_by = payload
                .get("sort_by")
                .and_then(|v| v.as_str())
                .unwrap_or("date_desc")
                .to_string();
            let st = state.lock().map_err(|_| "Estado indisponível".to_string())?.clone();
            let res = scan_directory(Path::new(path_str), recursive, &st, &sort_by)?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "scan_special" => {
            let mode = payload.get("mode").and_then(|v| v.as_str()).unwrap_or("timeline");
            let sort_by = payload
                .get("sort_by")
                .and_then(|v| v.as_str())
                .unwrap_or("date_desc");
            let st = state.lock().map_err(|_| "Estado indisponível".to_string())?.clone();
            let res = scan_special(mode, &st, sort_by);
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "pick_folder" => {
            let title = payload
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Escolher pasta");
            Ok(json!({ "path": ops::pick_folder(title) }))
        }
        "add_root_folder" => {
            let picked = match payload.get("path").and_then(|v| v.as_str()) {
                Some(p) if !p.is_empty() => Some(p.to_string()),
                _ => ops::pick_folder("Adicionar pasta de fotos"),
            };
            let Some(path_str) = picked else {
                return Ok(json!({ "added": false }));
            };
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            let display = st.add_root(Path::new(&path_str))?;
            let _ = st.save();
            let tree = build_folder_tree(&st.roots, 2);
            Ok(json!({ "added": true, "path": display, "roots": st.roots, "tree": tree }))
        }
        "remove_root_folder" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            let removed = st.remove_root(Path::new(path_str));
            let _ = st.save();
            let tree = build_folder_tree(&st.roots, 2);
            Ok(json!({ "removed": removed, "roots": st.roots, "tree": tree }))
        }
        "create_folder" => {
            let parent = payload.get("parent").and_then(|v| v.as_str()).ok_or("Pasta pai ausente")?;
            let name = payload.get("name").and_then(|v| v.as_str()).ok_or("Nome ausente")?;
            let created = ops::create_folder(Path::new(parent), name)?;
            let roots = state.lock().map_err(|_| "Estado indisponível".to_string())?.roots.clone();
            let tree = build_folder_tree(&roots, 2);
            Ok(json!({ "path": created, "tree": tree }))
        }
        "move_files" => {
            let paths: Vec<String> = serde_json::from_value(
                payload.get("paths").cloned().unwrap_or(json!([])),
            )
            .map_err(|e| e.to_string())?;
            let dest = payload.get("dest").and_then(|v| v.as_str()).ok_or("Destino ausente")?;
            let moved = ops::move_files(&paths, Path::new(dest))?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            for (old_p, new_p) in &moved {
                st.remap_path(Path::new(old_p), Path::new(new_p));
            }
            let _ = st.save();
            let tree = build_folder_tree(&st.roots, 2);
            Ok(json!({ "moved": moved.len(), "tree": tree }))
        }
        "copy_files" => {
            let paths: Vec<String> = serde_json::from_value(
                payload.get("paths").cloned().unwrap_or(json!([])),
            )
            .map_err(|e| e.to_string())?;
            let dest = payload.get("dest").and_then(|v| v.as_str()).ok_or("Destino ausente")?;
            let copied = ops::copy_files(&paths, Path::new(dest))?;
            let roots = state.lock().map_err(|_| "Estado indisponível".to_string())?.roots.clone();
            let tree = build_folder_tree(&roots, 2);
            Ok(json!({ "copied": copied.len(), "tree": tree }))
        }
        "rename_file" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let new_name = payload.get("new_name").and_then(|v| v.as_str()).ok_or("Nome ausente")?;
            let new_path = ops::rename_file(Path::new(path_str), new_name)?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            st.remap_path(Path::new(path_str), Path::new(&new_path));
            let _ = st.save();
            Ok(json!({ "path": new_path }))
        }
        "trash_files" => {
            let paths: Vec<String> = serde_json::from_value(
                payload.get("paths").cloned().unwrap_or(json!([])),
            )
            .map_err(|e| e.to_string())?;
            let count = ops::trash_files(&paths)?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            for p in &paths {
                st.remove_path_metadata(Path::new(p));
            }
            let _ = st.save();
            let tree = build_folder_tree(&st.roots, 2);
            Ok(json!({ "trashed": count, "tree": tree }))
        }
        "reveal_in_explorer" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            ops::reveal_in_explorer(Path::new(path_str))?;
            Ok(json!({ "ok": true }))
        }
        "copy_image" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            ops::copy_image_to_clipboard(Path::new(path_str))?;
            Ok(json!({ "ok": true }))
        }
        "toggle_favorite" => {
            let paths: Vec<String> = if let Some(arr) = payload.get("paths") {
                serde_json::from_value(arr.clone()).map_err(|e| e.to_string())?
            } else if let Some(p) = payload.get("path").and_then(|v| v.as_str()) {
                vec![p.to_string()]
            } else {
                return Err("Caminho ausente".to_string());
            };
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            let last = if paths.len() == 1 {
                st.toggle_favorite(Path::new(&paths[0]))
            } else {
                let any_unfav = paths.iter().any(|p| !st.is_favorite(Path::new(p)));
                for p in &paths {
                    let is_fav = st.is_favorite(Path::new(p));
                    if any_unfav && !is_fav {
                        st.toggle_favorite(Path::new(p));
                    } else if !any_unfav && is_fav {
                        st.toggle_favorite(Path::new(p));
                    }
                }
                any_unfav
            };
            let _ = st.save();
            Ok(json!({ "is_favorite": last, "favorites_count": st.favorites.len() }))
        }
        "set_theme" => {
            let theme = payload.get("theme").and_then(|v| v.as_str()).unwrap_or("dark");
            let normalized = if theme == "light" { "light" } else { "dark" };
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            st.theme = normalized.to_string();
            let _ = st.save();
            let _ = proxy.send_event(UserEvent::ApplyTheme(normalized.to_string()));
            Ok(json!({ "theme": normalized }))
        }
        "set_prefs" => {
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            if let Some(sz) = payload.get("thumb_size").and_then(|v| v.as_u64()) {
                st.thumb_size = (sz as u32).clamp(110, 420);
            }
            if let Some(sb) = payload.get("sort_by").and_then(|v| v.as_str()) {
                st.sort_by = sb.to_string();
            }
            if let Some(vm) = payload.get("view_mode").and_then(|v| v.as_str()) {
                st.view_mode = vm.to_string();
            }
            let _ = st.save();
            Ok(json!({ "ok": true }))
        }
        "get_image_info" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let info = inspect_image(Path::new(path_str))?;
            serde_json::to_value(info).map_err(|e| e.to_string())
        }
        "get_recipe" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            let recipe = st.get_recipe(Path::new(path_str));
            serde_json::to_value(recipe).map_err(|e| e.to_string())
        }
        "save_recipe" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recipe: EditRecipe = serde_json::from_value(
                payload.get("recipe").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;
            let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
            st.set_recipe(Path::new(path_str), recipe);
            let _ = st.save();
            Ok(json!({ "has_recipe": st.has_recipe(Path::new(path_str)), "edited_count": st.recipes.len() }))
        }
        "auto_enhance" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recipe = auto_enhance_recipe(Path::new(path_str))?;
            serde_json::to_value(recipe).map_err(|e| e.to_string())
        }
        "estimate_export" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recipe: EditRecipe = serde_json::from_value(
                payload.get("recipe").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;
            let opts: ExportOptions = serde_json::from_value(
                payload.get("options").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;
            let size = estimate_export_size(Path::new(path_str), &recipe, &opts)?;
            Ok(json!({ "size_bytes": size }))
        }
        "export_edited" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recipe: EditRecipe = serde_json::from_value(
                payload.get("recipe").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;
            let mut opts: ExportOptions = serde_json::from_value(
                payload.get("options").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;

            if opts.mode == "custom_path" && opts.target_path.is_none() {
                let ext = editor::format_extension(&opts.format);
                let stem = Path::new(path_str)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("imagem");
                let default_name = format!("{stem}_editada.{ext}");
                let Some(picked) = ops::pick_save_file(&default_name, ext) else {
                    return Ok(json!({ "cancelled": true }));
                };
                opts.target_path = Some(picked);
            }

            let res = export_edited(Path::new(path_str), &recipe, &opts)?;
            if opts.mode == "overwrite" {
                let mut st = state.lock().map_err(|_| "Estado indisponível".to_string())?;
                st.set_recipe(Path::new(path_str), EditRecipe::default());
                let _ = st.save();
            }
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "copy_edited" => {
            let path_str = payload.get("path").and_then(|v| v.as_str()).ok_or("Caminho ausente")?;
            let recipe: EditRecipe = serde_json::from_value(
                payload.get("recipe").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| e.to_string())?;
            copy_edited_to_clipboard(Path::new(path_str), &recipe)?;
            Ok(json!({ "ok": true }))
        }
        "run_batch" => {
            let req: BatchRequest = serde_json::from_value(payload).map_err(|e| e.to_string())?;
            let st = state.lock().map_err(|_| "Estado indisponível".to_string())?.clone();
            let proxy_cb = proxy.clone();
            let summary = run_batch(&req, &st, move |prog| {
                if let Ok(v) = serde_json::to_value(prog) {
                    emit_event(&proxy_cb, "batch_progress", &v);
                }
            });
            serde_json::to_value(summary).map_err(|e| e.to_string())
        }
        other => Err(format!("Comando desconhecido: {other}")),
    }
}

fn main() {
    let launch_arg = std::env::args().nth(1).filter(|s| !s.trim().is_empty()).map(|s| {
        let p = PathBuf::from(&s);
        normalize_display_path(&p)
    });

    let initial_state = AppState::load();
    let initial_dark = initial_state.theme != "light";
    let state = Arc::new(Mutex::new(initial_state));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("Miraciel")
        .with_window_icon(load_window_icon())
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size(LogicalSize::new(1140.0, 760.0))
        .with_min_inner_size(LogicalSize::new(760.0, 520.0))
        .build(&event_loop)
        .expect("Falha ao criar janela do Miraciel");

    if let Some(monitor) = window.primary_monitor() {
        let mon_pos = monitor.position();
        let mon_size = monitor.size();
        let win_size = window.outer_size();
        let x = mon_pos.x + ((mon_size.width as i32 - win_size.width as i32) / 2).max(0);
        let y = mon_pos.y + ((mon_size.height as i32 - win_size.height as i32) / 2).max(0);
        window.set_outer_position(tao::dpi::PhysicalPosition::new(x, y));
    }

    let hwnd_val = get_window_hwnd(&window);
    apply_dwm_theme(hwnd_val, initial_dark);

    let state_ipc = Arc::clone(&state);
    let proxy_ipc = proxy.clone();
    let launch_shared = Arc::new(Mutex::new(launch_arg));

    let proxy_drop = proxy.clone();
    let state_drop = Arc::clone(&state);

    let webview_data_dir = state::app_data_dir().join("webview");
    let _ = fs::create_dir_all(&webview_data_dir);
    let mut web_context = WebContext::new(Some(webview_data_dir));

    let webview = WebViewBuilder::with_web_context(&mut web_context)
        .with_asynchronous_custom_protocol("miraciel".into(), move |_webview_id, request, responder| {
            let uri = request.uri().to_string();
            let path_part = request.uri().path().to_string();

            match path_part.as_str() {
                "/" | "/index.html" => {
                    responder.respond(response_bytes(
                        StatusCode::OK,
                        "text/html; charset=utf-8",
                        INDEX_HTML.as_bytes().to_vec(),
                        "no-cache",
                    ));
                }
                "/styles.css" => {
                    responder.respond(response_bytes(
                        StatusCode::OK,
                        "text/css; charset=utf-8",
                        STYLES_CSS.as_bytes().to_vec(),
                        "no-cache",
                    ));
                }
                "/app.js" => {
                    responder.respond(response_bytes(
                        StatusCode::OK,
                        "application/javascript; charset=utf-8",
                        APP_JS.as_bytes().to_vec(),
                        "no-cache",
                    ));
                }
                "/logo.png" => {
                    responder.respond(response_bytes(
                        StatusCode::OK,
                        "image/png",
                        LOGO_PNG.to_vec(),
                        "public, max-age=86400",
                    ));
                }
                "/thumb" => {
                    let Some(file_path) = extract_query_param(&uri, "p") else {
                        responder.respond(response_bytes(
                            StatusCode::BAD_REQUEST,
                            "text/plain",
                            b"missing p".to_vec(),
                            "no-store",
                        ));
                        return;
                    };
                    let dim = extract_query_param(&uri, "s")
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(440);
                    rayon::spawn(move || {
                        match get_or_create_thumbnail(Path::new(&file_path), dim) {
                            Ok(bytes) => {
                                responder.respond(response_bytes(
                                    StatusCode::OK,
                                    "image/jpeg",
                                    bytes,
                                    "public, max-age=86400",
                                ));
                            }
                            Err(err) => {
                                responder.respond(response_bytes(
                                    StatusCode::NOT_FOUND,
                                    "text/plain; charset=utf-8",
                                    err.into_bytes(),
                                    "no-store",
                                ));
                            }
                        }
                    });
                }
                "/file" => {
                    let Some(file_path) = extract_query_param(&uri, "p") else {
                        responder.respond(response_bytes(
                            StatusCode::BAD_REQUEST,
                            "text/plain",
                            b"missing p".to_vec(),
                            "no-store",
                        ));
                        return;
                    };
                    rayon::spawn(move || {
                        let p = Path::new(&file_path);
                        match fs::read(p) {
                            Ok(bytes) => {
                                responder.respond(response_bytes(
                                    StatusCode::OK,
                                    mime_for_path(p),
                                    bytes,
                                    "private, max-age=300",
                                ));
                            }
                            Err(err) => {
                                responder.respond(response_bytes(
                                    StatusCode::NOT_FOUND,
                                    "text/plain; charset=utf-8",
                                    err.to_string().into_bytes(),
                                    "no-store",
                                ));
                            }
                        }
                    });
                }
                _ => {
                    responder.respond(response_bytes(
                        StatusCode::NOT_FOUND,
                        "text/plain",
                        b"not found".to_vec(),
                        "no-store",
                    ));
                }
            }
        })
        .with_ipc_handler(move |req| {
            let body = req.body().clone();
            let Ok(env) = serde_json::from_str::<IpcEnvelope>(&body) else {
                return;
            };
            let st = Arc::clone(&state_ipc);
            let px = proxy_ipc.clone();
            let launch_opt = if env.cmd == "get_init" {
                launch_shared.lock().ok().and_then(|mut g| g.take())
            } else {
                None
            };
            std::thread::spawn(move || {
                let result = handle_command(&env.cmd, env.payload, &st, &px, launch_opt);
                let resp = match result {
                    Ok(data) => IpcResponse {
                        id: env.id,
                        ok: true,
                        data: Some(data),
                        error: None,
                    },
                    Err(error) => IpcResponse {
                        id: env.id,
                        ok: false,
                        data: None,
                        error: Some(error),
                    },
                };
                send_ipc_response(&px, &resp);
            });
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                if let Some(first) = paths.first() {
                    if first.is_dir() {
                        let p = normalize_display_path(first);
                        if let Ok(mut st) = state_drop.lock() {
                            let _ = st.add_root(first);
                            let _ = st.save();
                        }
                        emit_event(&proxy_drop, "drop_folder", &json!({ "path": p }));
                    } else if first.is_file() && is_image_path(first) {
                        let p = normalize_display_path(first);
                        let parent = first
                            .parent()
                            .map(normalize_display_path)
                            .unwrap_or_default();
                        emit_event(&proxy_drop, "drop_file", &json!({ "path": p, "folder": parent }));
                    }
                }
            }
            false
        })
        .with_url("http://miraciel.localhost/index.html")
        .build(&window)
        .expect("Falha ao inicializar WebView2 no Miraciel");

    let proxy_loop = proxy.clone();
    let mut last_maximized = window.is_maximized();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let is_max = window.is_maximized();
                if is_max != last_maximized {
                    last_maximized = is_max;
                    emit_event(&proxy_loop, "window_maximized", &json!({ "maximized": is_max }));
                }
            }
            Event::UserEvent(UserEvent::EvalScript(script)) => {
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::ApplyTheme(theme)) => {
                apply_dwm_theme(hwnd_val, theme != "light");
            }
            Event::UserEvent(UserEvent::WinMinimize) => {
                window.set_minimized(true);
            }
            Event::UserEvent(UserEvent::WinToggleMaximize) => {
                let next = !window.is_maximized();
                window.set_maximized(next);
                last_maximized = next;
                emit_event(&proxy_loop, "window_maximized", &json!({ "maximized": next }));
            }
            Event::UserEvent(UserEvent::WinClose) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::WinDrag) => {
                let _ = window.drag_window();
            }
            _ => {}
        }
    });
}
