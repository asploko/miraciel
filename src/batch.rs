use crate::editor::{apply_recipe, encode_image, format_extension, unique_output_path};
use crate::metadata::open_oriented;
use crate::state::AppState;
use chrono::{DateTime, Local};
use image::imageops::{self, FilterType};
use image::DynamicImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRequest {
    pub paths: Vec<String>,
    pub format: String, // "keep" | "jpeg" | "png" | "webp" | "bmp"
    #[serde(default = "default_quality")]
    pub quality: u8,
    #[serde(default = "default_resize_mode")]
    pub resize_mode: String, // "keep" | "max_width" | "max_height" | "percent" | "aspect_crop"
    #[serde(default)]
    pub resize_value: u32,
    #[serde(default)]
    pub aspect_ratio: Option<String>,
    #[serde(default = "default_pattern")]
    pub rename_pattern: String,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default = "default_true")]
    pub apply_saved_recipes: bool,
}

fn default_quality() -> u8 {
    90
}

fn default_resize_mode() -> String {
    "keep".to_string()
}

fn default_pattern() -> String {
    "{nome}".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchProgress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub output_dir: Option<String>,
    pub errors: Vec<String>,
}

fn parse_aspect(s: &str) -> Option<f32> {
    match s {
        "1:1" => Some(1.0),
        "4:5" => Some(4.0 / 5.0),
        "4:3" => Some(4.0 / 3.0),
        "3:2" => Some(3.0 / 2.0),
        "16:9" => Some(16.0 / 9.0),
        "9:16" => Some(9.0 / 16.0),
        _ => None,
    }
}

fn center_crop_aspect(img: DynamicImage, target_ratio: f32) -> DynamicImage {
    let w = img.width();
    let h = img.height();
    let cur = w as f32 / h.max(1) as f32;
    if (cur - target_ratio).abs() < 0.01 {
        return img;
    }
    let (cw, ch) = if cur > target_ratio {
        let new_w = ((h as f32 * target_ratio).round() as u32).max(1).min(w);
        (new_w, h)
    } else {
        let new_h = ((w as f32 / target_ratio).round() as u32).max(1).min(h);
        (w, new_h)
    };
    let x = (w - cw) / 2;
    let y = (h - ch) / 2;
    DynamicImage::ImageRgba8(imageops::crop_imm(&img.to_rgba8(), x, y, cw, ch).to_image())
}

fn sanitize_filename(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let cleaned: String = name
        .chars()
        .map(|c| if invalid.contains(&c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "imagem".to_string()
    } else {
        trimmed.to_string()
    }
}

fn apply_resize_mode(img: DynamicImage, req: &BatchRequest) -> DynamicImage {
    let w = img.width();
    let h = img.height();
    match req.resize_mode.as_str() {
        "max_width" if req.resize_value > 0 && w > req.resize_value => {
            let ratio = req.resize_value as f64 / w as f64;
            let nh = (h as f64 * ratio).round().max(1.0) as u32;
            img.resize_exact(req.resize_value, nh, FilterType::Lanczos3)
        }
        "max_height" if req.resize_value > 0 && h > req.resize_value => {
            let ratio = req.resize_value as f64 / h as f64;
            let nw = (w as f64 * ratio).round().max(1.0) as u32;
            img.resize_exact(nw, req.resize_value, FilterType::Lanczos3)
        }
        "percent" if req.resize_value > 0 && req.resize_value != 100 => {
            let scale = (req.resize_value.clamp(5, 400) as f64) / 100.0;
            let nw = (w as f64 * scale).round().max(1.0) as u32;
            let nh = (h as f64 * scale).round().max(1.0) as u32;
            img.resize_exact(nw, nh, FilterType::Lanczos3)
        }
        "aspect_crop" => {
            if let Some(ratio) = req.aspect_ratio.as_deref().and_then(parse_aspect) {
                let cropped = center_crop_aspect(img, ratio);
                if req.resize_value > 0 && cropped.width() > req.resize_value {
                    let s = req.resize_value as f64 / cropped.width() as f64;
                    let nh = (cropped.height() as f64 * s).round().max(1.0) as u32;
                    cropped.resize_exact(req.resize_value, nh, FilterType::Lanczos3)
                } else {
                    cropped
                }
            } else {
                img
            }
        }
        _ => img,
    }
}

pub fn run_batch<F>(req: &BatchRequest, state: &AppState, on_progress: F) -> BatchSummary
where
    F: Fn(BatchProgress) + Sync,
{
    let total = req.paths.len();
    let done = AtomicUsize::new(0);
    let succeeded = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let bytes_before = std::sync::atomic::AtomicU64::new(0);
    let bytes_after = std::sync::atomic::AtomicU64::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

    let out_dir_opt = req
        .output_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    if let Some(ref od) = out_dir_opt {
        let _ = fs::create_dir_all(od);
    }

    req.paths.par_iter().enumerate().for_each(|(idx, p_str)| {
        let path = Path::new(p_str);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("imagem")
            .to_string();

        let result: Result<u64, String> = (|| {
            let meta = fs::metadata(path).map_err(|e| format!("{file_name}: {e}"))?;
            bytes_before.fetch_add(meta.len(), Ordering::Relaxed);

            let date_str = meta
                .modified()
                .ok()
                .map(|t| {
                    let dt: DateTime<Local> = t.into();
                    dt.format("%Y-%m-%d").to_string()
                })
                .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());

            let mut img = open_oriented(path).map_err(|e| format!("{file_name}: {e}"))?;
            if req.apply_saved_recipes && state.has_recipe(path) {
                let recipe = state.get_recipe(path);
                img = apply_recipe(img, &recipe);
            }
            img = apply_resize_mode(img, req);

            let orig_ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jpg")
                .to_ascii_lowercase();
            let fmt = if req.format == "keep" || req.format.is_empty() {
                orig_ext.as_str()
            } else {
                req.format.as_str()
            };
            let ext = format_extension(fmt);
            let encoded = encode_image(&img, fmt, req.quality)
                .map_err(|e| format!("{file_name}: {e}"))?;

            let orig_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("imagem");
            let seq = format!("{:03}", idx + 1);
            let pattern = if req.rename_pattern.trim().is_empty() {
                "{nome}"
            } else {
                req.rename_pattern.trim()
            };
            let new_stem = pattern
                .replace("{nome}", orig_stem)
                .replace("{seq}", &seq)
                .replace("{data}", &date_str)
                .replace("{largura}", &img.width().to_string())
                .replace("{altura}", &img.height().to_string());
            let new_stem = sanitize_filename(&new_stem);

            let target_dir = out_dir_opt
                .as_deref()
                .or_else(|| path.parent())
                .unwrap_or_else(|| Path::new("."));
            let target = unique_output_path(target_dir, &new_stem, ext);
            fs::write(&target, &encoded).map_err(|e| format!("{file_name}: {e}"))?;
            Ok(encoded.len() as u64)
        })();

        match result {
            Ok(sz) => {
                succeeded.fetch_add(1, Ordering::Relaxed);
                bytes_after.fetch_add(sz, Ordering::Relaxed);
            }
            Err(e) => {
                failed.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut errs) = errors.lock() {
                    if errs.len() < 20 {
                        errs.push(e);
                    }
                }
            }
        }

        let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
        on_progress(BatchProgress {
            done: finished,
            total,
            current: file_name,
        });
    });

    BatchSummary {
        total,
        succeeded: succeeded.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        bytes_before: bytes_before.load(Ordering::Relaxed),
        bytes_after: bytes_after.load(Ordering::Relaxed),
        output_dir: out_dir_opt.map(|p| p.to_string_lossy().to_string()),
        errors: errors.into_inner().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn batch_converts_resizes_and_renames() {
        let dir = std::env::temp_dir().join("miraciel_test_batch");
        let _ = fs::remove_dir_all(&dir);
        let out_dir = dir.join("out");
        fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("a.png");
        let p2 = dir.join("b.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(400, 200, Rgb([20, 140, 220])));
        img.save(&p1).unwrap();
        img.save(&p2).unwrap();

        let req = BatchRequest {
            paths: vec![
                p1.to_string_lossy().to_string(),
                p2.to_string_lossy().to_string(),
            ],
            format: "jpeg".to_string(),
            quality: 85,
            resize_mode: "aspect_crop".to_string(),
            resize_value: 100,
            aspect_ratio: Some("1:1".to_string()),
            rename_pattern: "lote_{seq}".to_string(),
            output_dir: Some(out_dir.to_string_lossy().to_string()),
            apply_saved_recipes: false,
        };

        let st = AppState::default();
        let summary = run_batch(&req, &st, |_| {});
        assert_eq!(summary.succeeded, 2);
        assert_eq!(summary.failed, 0);

        let produced = image::open(out_dir.join("lote_001.jpg")).unwrap();
        assert_eq!(produced.width(), 100);
        assert_eq!(produced.height(), 100);

        let _ = fs::remove_dir_all(&dir);
    }
}
