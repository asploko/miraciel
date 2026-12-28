use crate::state::{normalize_display_path, normalize_path_key, AppState};
use chrono::{DateTime, Datelike, Local, NaiveDate};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "gif", "tif", "tiff", "ico"];

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "$recycle.bin",
    "system volume information",
    "__pycache__",
    ".cache",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Breadcrumb {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderNode {
    pub path: String,
    pub name: String,
    pub photo_count: usize,
    pub total_count: usize,
    pub preview_paths: Vec<String>,
    pub has_children: bool,
    pub children: Vec<FolderNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub ext: String,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub date_group: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub is_favorite: bool,
    pub has_recipe: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub current_dir: String,
    pub current_name: String,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub subfolders: Vec<FolderNode>,
    pub items: Vec<MediaItem>,
    pub total_bytes: u64,
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            IMAGE_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

fn should_skip_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if SKIP_DIRS.contains(&lower.as_str()) {
        return true;
    }
    lower.starts_with('.') && lower != "."
}

fn folder_display_name(path: &Path) -> String {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if !name.is_empty() {
            return name.to_string();
        }
    }
    normalize_display_path(path)
}

fn pt_month_name(month: u32) -> &'static str {
    match month {
        1 => "Janeiro",
        2 => "Fevereiro",
        3 => "Março",
        4 => "Abril",
        5 => "Maio",
        6 => "Junho",
        7 => "Julho",
        8 => "Agosto",
        9 => "Setembro",
        10 => "Outubro",
        11 => "Novembro",
        12 => "Dezembro",
        _ => "",
    }
}

pub fn format_date_group(modified: SystemTime, today: NaiveDate) -> String {
    let dt: DateTime<Local> = modified.into();
    let d = dt.date_naive();
    let diff = today.signed_duration_since(d).num_days();
    if diff == 0 {
        "Hoje".to_string()
    } else if diff == 1 {
        "Ontem".to_string()
    } else if diff > 1 && diff <= 6 {
        "Últimos 7 dias".to_string()
    } else {
        format!("{} de {}", pt_month_name(d.month()), d.year())
    }
}

fn folder_stats(dir: &Path, max_scan_entries: usize) -> (usize, usize, Vec<String>, bool) {
    let mut direct_count = 0usize;
    let mut total_count = 0usize;
    let mut previews: Vec<(u64, String)> = Vec::new();
    let mut has_children = false;

    if let Ok(read) = fs::read_dir(dir) {
        for entry in read.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if !should_skip_dir(&p) {
                    has_children = true;
                }
            } else if p.is_file() && is_image_path(&p) {
                direct_count += 1;
            }
        }
    }

    let mut seen = 0usize;
    for entry in WalkDir::new(dir)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !should_skip_dir(e.path()))
        .flatten()
    {
        seen += 1;
        if seen > max_scan_entries {
            break;
        }
        let p = entry.path();
        if p.is_file() && is_image_path(p) {
            total_count += 1;
            if previews.len() < 12 {
                let mtime = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                previews.push((mtime, normalize_display_path(p)));
            }
        }
    }

    previews.sort_by(|a, b| b.0.cmp(&a.0));
    let preview_paths = previews.into_iter().take(4).map(|(_, p)| p).collect();
    (direct_count, total_count, preview_paths, has_children)
}

pub fn build_folder_node(dir: &Path, depth_left: usize) -> Option<FolderNode> {
    if !dir.is_dir() {
        return None;
    }
    let (photo_count, total_count, preview_paths, has_children) = folder_stats(dir, 1500);
    let mut children = Vec::new();
    if depth_left > 0 {
        if let Ok(read) = fs::read_dir(dir) {
            let mut subdirs: Vec<PathBuf> = read
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && !should_skip_dir(p))
                .collect();
            subdirs.sort_by_key(|p| folder_display_name(p).to_lowercase());
            for sub in subdirs {
                if let Some(node) = build_folder_node(&sub, depth_left - 1) {
                    children.push(node);
                }
            }
        }
    }

    Some(FolderNode {
        path: normalize_display_path(dir),
        name: folder_display_name(dir),
        photo_count,
        total_count,
        preview_paths,
        has_children,
        children,
    })
}

pub fn build_folder_tree(roots: &[String], max_depth: usize) -> Vec<FolderNode> {
    roots
        .iter()
        .filter_map(|r| build_folder_node(Path::new(r), max_depth))
        .collect()
}

pub fn build_breadcrumbs(dir: &Path, roots: &[String]) -> Vec<Breadcrumb> {
    let dir_key = normalize_path_key(dir);
    let matching_root = roots
        .iter()
        .filter(|r| {
            let rk = normalize_path_key(Path::new(r));
            dir_key == rk || dir_key.starts_with(&format!("{rk}\\"))
        })
        .max_by_key(|r| r.len());

    let mut crumbs = Vec::new();
    if let Some(root_str) = matching_root {
        let root_path = Path::new(root_str);
        crumbs.push(Breadcrumb {
            name: folder_display_name(root_path),
            path: normalize_display_path(root_path),
        });
        if let Ok(rel) = dir.strip_prefix(root_path) {
            let mut acc = root_path.to_path_buf();
            for comp in rel.components() {
                acc.push(comp);
                crumbs.push(Breadcrumb {
                    name: comp.as_os_str().to_string_lossy().to_string(),
                    path: normalize_display_path(&acc),
                });
            }
        }
    } else {
        let mut cur = Some(dir);
        while let Some(p) = cur {
            crumbs.push(Breadcrumb {
                name: folder_display_name(p),
                path: normalize_display_path(p),
            });
            cur = p.parent();
        }
        crumbs.reverse();
    }
    crumbs
}

fn make_media_item(path: &Path, state: &AppState, today: NaiveDate) -> Option<MediaItem> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
    let modified_ms = modified
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let dims = image::image_dimensions(path).ok();

    Some(MediaItem {
        path: normalize_display_path(path),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        folder: path
            .parent()
            .map(normalize_display_path)
            .unwrap_or_default(),
        ext,
        size_bytes: meta.len(),
        modified_ms,
        date_group: format_date_group(modified, today),
        width: dims.map(|d| d.0),
        height: dims.map(|d| d.1),
        is_favorite: state.is_favorite(path),
        has_recipe: state.has_recipe(path),
    })
}

pub fn sort_items(items: &mut [MediaItem], sort_by: &str) {
    match sort_by {
        "date_asc" => items.sort_by_key(|i| i.modified_ms),
        "name_asc" => items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        "name_desc" => items.sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase())),
        "size_desc" => items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
        "size_asc" => items.sort_by_key(|i| i.size_bytes),
        _ => items.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms)),
    }
}

pub fn scan_directory(dir: &Path, recursive: bool, state: &AppState, sort_by: &str) -> Result<ScanResult, String> {
    if !dir.is_dir() {
        return Err("A pasta não existe ou não está acessível.".to_string());
    }
    let today = Local::now().date_naive();

    let mut subfolders = Vec::new();
    let mut image_paths = Vec::new();

    if recursive {
        for entry in WalkDir::new(dir)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !should_skip_dir(e.path()))
            .flatten()
        {
            let p = entry.path();
            if p.is_file() && is_image_path(p) {
                image_paths.push(p.to_path_buf());
            }
        }
    } else if let Ok(read) = fs::read_dir(dir) {
        let mut sub_paths = Vec::new();
        for entry in read.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if !should_skip_dir(&p) {
                    sub_paths.push(p);
                }
            } else if p.is_file() && is_image_path(&p) {
                image_paths.push(p);
            }
        }
        sub_paths.sort_by_key(|p| folder_display_name(p).to_lowercase());
        subfolders = sub_paths
            .par_iter()
            .filter_map(|sub| build_folder_node(sub, 0))
            .collect();
    }

    let mut items: Vec<MediaItem> = image_paths
        .par_iter()
        .filter_map(|p| make_media_item(p, state, today))
        .collect();
    sort_items(&mut items, sort_by);
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    Ok(ScanResult {
        current_dir: normalize_display_path(dir),
        current_name: folder_display_name(dir),
        breadcrumbs: build_breadcrumbs(dir, &state.roots),
        subfolders,
        items,
        total_bytes,
    })
}

pub fn scan_special(mode: &str, state: &AppState, sort_by: &str) -> ScanResult {
    let today = Local::now().date_naive();
    let mut seen = std::collections::HashSet::new();
    let mut paths = Vec::new();

    for root in &state.roots {
        let root_path = Path::new(root);
        if !root_path.is_dir() {
            continue;
        }
        for entry in WalkDir::new(root_path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !should_skip_dir(e.path()))
            .flatten()
        {
            let p = entry.path();
            if p.is_file() && is_image_path(p) {
                let key = normalize_path_key(p);
                if seen.insert(key) {
                    paths.push(p.to_path_buf());
                }
            }
        }
    }

    // Include favorited/edited files even if outside monitored roots
    if mode == "favorites" {
        for fav in &state.favorites {
            let p = Path::new(fav);
            if p.is_file() && is_image_path(p) && seen.insert(normalize_path_key(p)) {
                paths.push(p.to_path_buf());
            }
        }
    }

    let cutoff_ms = SystemTime::now()
        .checked_sub(Duration::from_secs(7 * 24 * 3600))
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let mut items: Vec<MediaItem> = paths
        .par_iter()
        .filter_map(|p| make_media_item(p, state, today))
        .filter(|item| match mode {
            "favorites" => item.is_favorite,
            "recent" => item.modified_ms >= cutoff_ms,
            "edited" => item.has_recipe,
            _ => true,
        })
        .collect();

    sort_items(&mut items, sort_by);
    let total_bytes = items.iter().map(|i| i.size_bytes).sum();

    let (title, key_name) = match mode {
        "favorites" => ("Favoritas", "special:favorites"),
        "recent" => ("Recentes", "special:recent"),
        "edited" => ("Editadas", "special:edited"),
        _ => ("Linha do Tempo", "special:timeline"),
    };

    ScanResult {
        current_dir: key_name.to_string(),
        current_name: title.to_string(),
        breadcrumbs: vec![Breadcrumb {
            name: title.to_string(),
            path: key_name.to_string(),
        }],
        subfolders: Vec::new(),
        items,
        total_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage};

    #[test]
    fn scans_real_folders_and_subfolders() {
        let base = std::env::temp_dir().join("miraciel_test_lib");
        let _ = fs::remove_dir_all(&base);
        let sub = base.join("Viagem");
        fs::create_dir_all(&sub).unwrap();

        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(32, 32, Rgb([10, 20, 30])));
        img.save(base.join("root.png")).unwrap();
        img.save(sub.join("praia.png")).unwrap();
        fs::write(base.join("notes.txt"), "ignore").unwrap();

        let mut st = AppState::default();
        st.roots = vec![normalize_display_path(&base)];

        let res = scan_directory(&base, false, &st, "name_asc").unwrap();
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].name, "root.png");
        assert_eq!(res.subfolders.len(), 1);
        assert_eq!(res.subfolders[0].name, "Viagem");
        assert_eq!(res.subfolders[0].photo_count, 1);

        let timeline = scan_special("timeline", &st, "date_desc");
        assert_eq!(timeline.items.len(), 2);

        let _ = fs::remove_dir_all(&base);
    }
}
