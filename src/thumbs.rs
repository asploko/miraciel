use crate::metadata::{apply_exif_orientation, read_exif_orientation};
use crate::state::normalize_path_key;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::ExtendedColorType;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn thumbs_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Miraciel")
        .join("thumbs")
}

fn cache_key(path: &Path, max_dim: u32) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Falha ao acessar arquivo: {e}"))?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let size = meta.len();
    let mut hasher = Sha256::new();
    hasher.update(normalize_path_key(path).as_bytes());
    hasher.update(b"|");
    hasher.update(mtime.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(size.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(max_dim.to_string().as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

pub fn get_or_create_thumbnail(path: &Path, max_dim: u32) -> Result<Vec<u8>, String> {
    let clamped = max_dim.clamp(120, 640);
    let key = cache_key(path, clamped)?;
    let cache_dir = thumbs_cache_dir();
    let cache_file = cache_dir.join(format!("{key}.jpg"));

    if let Ok(bytes) = fs::read(&cache_file) {
        if !bytes.is_empty() {
            return Ok(bytes);
        }
    }

    let raw = image::open(path).map_err(|e| format!("Erro ao decodificar imagem: {e}"))?;
    let orientation = read_exif_orientation(path);
    let oriented = apply_exif_orientation(raw, orientation);

    let thumb = if oriented.width() > clamped || oriented.height() > clamped {
        oriented.resize(clamped, clamped, FilterType::Triangle)
    } else {
        oriented
    };

    let rgb = thumb.to_rgb8();
    let mut out = Vec::with_capacity(32 * 1024);
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 84);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("Erro ao codificar miniatura: {e}"))?;

    let _ = fs::create_dir_all(&cache_dir);
    let _ = fs::write(&cache_file, &out);

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb, RgbImage};

    #[test]
    fn generates_and_caches_jpeg_thumbnail() {
        let dir = std::env::temp_dir().join("miraciel_test_thumbs");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("big.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(800, 600, Rgb([40, 120, 220])));
        img.save(&file).unwrap();

        let first = get_or_create_thumbnail(&file, 256).unwrap();
        assert!(first.len() > 2);
        assert_eq!(&first[0..2], &[0xFF, 0xD8]); // JPEG SOI

        let second = get_or_create_thumbnail(&file, 256).unwrap();
        assert_eq!(first, second);

        let _ = fs::remove_dir_all(&dir);
    }
}
