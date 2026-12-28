use chrono::{DateTime, Local};
use exif::{In, Reader, Tag, Value};
use image::DynamicImage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageInfo {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub megapixels: f64,
    pub size_bytes: u64,
    pub modified_display: String,
    pub modified_ms: u64,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub date_taken: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<String>,
    pub focal_length: Option<String>,
    pub orientation: u32,
    pub palette: Vec<String>,
}

pub fn read_exif_orientation(path: &Path) -> u32 {
    let Ok(file) = File::open(path) else {
        return 1;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif_data) = Reader::new().read_from_container(&mut reader) else {
        return 1;
    };
    exif_data
        .get_field(Tag::Orientation, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1)
}

pub fn apply_exif_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

pub fn open_oriented(path: &Path) -> Result<DynamicImage, String> {
    let img = image::open(path).map_err(|e| format!("Não foi possível abrir a imagem: {e}"))?;
    let orientation = read_exif_orientation(path);
    Ok(apply_exif_orientation(img, orientation))
}

fn read_exif_string(exif: &exif::Exif, tag: Tag) -> Option<String> {
    exif.get_field(tag, In::PRIMARY).map(|f| {
        let s = f.display_value().with_unit(exif).to_string();
        s.trim_matches('"').trim().to_string()
    }).filter(|s| !s.is_empty())
}

fn format_aperture(exif: &exif::Exif) -> Option<String> {
    let field = exif.get_field(Tag::FNumber, In::PRIMARY)?;
    if let Value::Rational(ref vals) = field.value {
        if let Some(r) = vals.first() {
            if r.denom != 0 {
                let f = r.num as f64 / r.denom as f64;
                return Some(format!("f/{f:.1}"));
            }
        }
    }
    Some(field.display_value().to_string())
}

fn format_shutter(exif: &exif::Exif) -> Option<String> {
    let field = exif.get_field(Tag::ExposureTime, In::PRIMARY)?;
    if let Value::Rational(ref vals) = field.value {
        if let Some(r) = vals.first() {
            if r.denom != 0 && r.num != 0 {
                let val = r.num as f64 / r.denom as f64;
                if val < 1.0 {
                    let inv = (1.0 / val).round() as u64;
                    return Some(format!("1/{inv}s"));
                }
                return Some(format!("{val:.1}s"));
            }
        }
    }
    Some(field.display_value().to_string())
}

fn format_focal(exif: &exif::Exif) -> Option<String> {
    let field = exif.get_field(Tag::FocalLength, In::PRIMARY)?;
    if let Value::Rational(ref vals) = field.value {
        if let Some(r) = vals.first() {
            if r.denom != 0 {
                let mm = r.num as f64 / r.denom as f64;
                return Some(format!("{mm:.0} mm"));
            }
        }
    }
    Some(field.display_value().to_string())
}

pub fn extract_palette(img: &DynamicImage, count: usize) -> Vec<String> {
    let thumb = img.thumbnail(48, 48).to_rgb8();
    let mut bins: HashMap<(u8, u8, u8), (u64, u64, u64, u64)> = HashMap::new();
    for p in thumb.pixels() {
        let key = (p[0] / 24, p[1] / 24, p[2] / 24);
        let entry = bins.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += p[0] as u64;
        entry.1 += p[1] as u64;
        entry.2 += p[2] as u64;
        entry.3 += 1;
    }

    let mut ranked: Vec<(u64, [u8; 3])> = bins
        .into_values()
        .map(|(r, g, b, c)| {
            let avg = [(r / c) as u8, (g / c) as u8, (b / c) as u8];
            (c, avg)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0));

    let mut selected: Vec<[u8; 3]> = Vec::new();
    for &(_, rgb) in &ranked {
        if selected.len() >= count {
            break;
        }
        let far_enough = selected.iter().all(|s| {
            let dr = rgb[0] as i32 - s[0] as i32;
            let dg = rgb[1] as i32 - s[1] as i32;
            let db = rgb[2] as i32 - s[2] as i32;
            (dr * dr + dg * dg + db * db) > 1600
        });
        if far_enough {
            selected.push(rgb);
        }
    }

    // Fill remaining slots if image is very monochromatic
    for &(_, rgb) in &ranked {
        if selected.len() >= count {
            break;
        }
        if !selected.contains(&rgb) {
            selected.push(rgb);
        }
    }

    selected
        .into_iter()
        .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
        .collect()
}

pub fn inspect_image(path: &Path) -> Result<ImageInfo, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Falha ao ler metadados: {e}"))?;
    let size_bytes = meta.len();
    let modified = meta.modified().ok();
    let modified_ms = modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let modified_display = modified
        .map(|t| {
            let dt: DateTime<Local> = t.into();
            dt.format("%d/%m/%Y às %H:%M").to_string()
        })
        .unwrap_or_else(|| "—".to_string());

    let orientation = read_exif_orientation(path);
    let img = image::open(path).map_err(|e| format!("Não foi possível abrir a imagem: {e}"))?;
    let img = apply_exif_orientation(img, orientation);
    let width = img.width();
    let height = img.height();
    let megapixels = ((width as f64 * height as f64) / 1_000_000.0 * 10.0).round() / 10.0;
    let palette = extract_palette(&img, 5);

    let mut camera = None;
    let mut lens = None;
    let mut date_taken = None;
    let mut aperture = None;
    let mut shutter_speed = None;
    let mut iso = None;
    let mut focal_length = None;

    if let Ok(file) = File::open(path) {
        let mut reader = BufReader::new(file);
        if let Ok(exif) = Reader::new().read_from_container(&mut reader) {
            let make = read_exif_string(&exif, Tag::Make);
            let model = read_exif_string(&exif, Tag::Model);
            camera = match (make, model) {
                (Some(mk), Some(md)) => {
                    if md.to_lowercase().starts_with(&mk.to_lowercase()) {
                        Some(md)
                    } else {
                        Some(format!("{mk} {md}"))
                    }
                }
                (None, Some(md)) => Some(md),
                (Some(mk), None) => Some(mk),
                (None, None) => None,
            };
            lens = read_exif_string(&exif, Tag::LensModel);
            date_taken = read_exif_string(&exif, Tag::DateTimeOriginal);
            aperture = format_aperture(&exif);
            shutter_speed = format_shutter(&exif);
            iso = read_exif_string(&exif, Tag::PhotographicSensitivity).map(|v| format!("ISO {v}"));
            focal_length = format_focal(&exif);
        }
    }

    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let folder = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let format = path
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| "IMG".to_string());

    Ok(ImageInfo {
        path: path.to_string_lossy().to_string(),
        name,
        folder,
        format,
        width,
        height,
        megapixels,
        size_bytes,
        modified_display,
        modified_ms,
        camera,
        lens,
        date_taken,
        aperture,
        shutter_speed,
        iso,
        focal_length,
        orientation,
        palette,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn extract_palette_returns_hex_colors() {
        let mut buf = RgbImage::new(40, 40);
        for (x, y, p) in buf.enumerate_pixels_mut() {
            *p = if x < 20 && y < 20 {
                Rgb([220, 40, 40])
            } else if x >= 20 && y < 20 {
                Rgb([30, 140, 240])
            } else if x < 20 && y >= 20 {
                Rgb([30, 200, 90])
            } else {
                Rgb([240, 200, 40])
            };
        }
        let img = DynamicImage::ImageRgb8(buf);
        let pal = extract_palette(&img, 4);
        assert_eq!(pal.len(), 4);
        assert!(pal.iter().all(|c| c.starts_with('#') && c.len() == 7));
    }

    #[test]
    fn inspect_image_reads_synthetic_png() {
        let dir = std::env::temp_dir().join("miraciel_test_meta");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("sample.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(120, 80, Rgb([10, 132, 255])));
        img.save(&file).unwrap();

        let info = inspect_image(&file).unwrap();
        assert_eq!(info.width, 120);
        assert_eq!(info.height, 80);
        assert_eq!(info.format, "PNG");
        assert!(!info.palette.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
