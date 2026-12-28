use crate::metadata::open_oriented;
use arboard::{Clipboard, ImageData};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ExtendedColorType, ImageFormat, Rgba, RgbaImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RedactionBox {
    pub kind: String, // "blur" | "mosaic" | "solid"
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_strength")]
    pub strength: f32,
    #[serde(default)]
    pub color: Option<String>,
}

fn default_strength() -> f32 {
    0.6
}

fn default_filter_id() -> String {
    "none".to_string()
}

fn default_filter_intensity() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EditRecipe {
    #[serde(default)]
    pub rotate_90: i32,
    #[serde(default)]
    pub straighten: f32,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default)]
    pub crop: Option<CropRect>,

    #[serde(default)]
    pub exposure: f32,
    #[serde(default)]
    pub contrast: f32,
    #[serde(default)]
    pub brightness: f32,
    #[serde(default)]
    pub highlights: f32,
    #[serde(default)]
    pub shadows: f32,
    #[serde(default)]
    pub saturation: f32,
    #[serde(default)]
    pub vibrance: f32,
    #[serde(default)]
    pub temperature: f32,
    #[serde(default)]
    pub tint: f32,
    #[serde(default)]
    pub sharpness: f32,
    #[serde(default)]
    pub vignette: f32,

    #[serde(default = "default_filter_id")]
    pub filter_id: String,
    #[serde(default = "default_filter_intensity")]
    pub filter_intensity: f32,

    #[serde(default)]
    pub redactions: Vec<RedactionBox>,
}

impl Default for EditRecipe {
    fn default() -> Self {
        Self {
            rotate_90: 0,
            straighten: 0.0,
            flip_h: false,
            flip_v: false,
            crop: None,
            exposure: 0.0,
            contrast: 0.0,
            brightness: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            temperature: 0.0,
            tint: 0.0,
            sharpness: 0.0,
            vignette: 0.0,
            filter_id: default_filter_id(),
            filter_intensity: default_filter_intensity(),
            redactions: Vec::new(),
        }
    }
}

impl EditRecipe {
    pub fn is_identity(&self) -> bool {
        let rot = ((self.rotate_90 % 360) + 360) % 360;
        let has_crop = self
            .crop
            .as_ref()
            .map(|c| c.x > 0.001 || c.y > 0.001 || c.w < 0.999 || c.h < 0.999)
            .unwrap_or(false);
        rot == 0
            && self.straighten.abs() < 0.05
            && !self.flip_h
            && !self.flip_v
            && !has_crop
            && self.exposure.abs() < 0.1
            && self.contrast.abs() < 0.1
            && self.brightness.abs() < 0.1
            && self.highlights.abs() < 0.1
            && self.shadows.abs() < 0.1
            && self.saturation.abs() < 0.1
            && self.vibrance.abs() < 0.1
            && self.temperature.abs() < 0.1
            && self.tint.abs() < 0.1
            && self.sharpness.abs() < 0.1
            && self.vignette.abs() < 0.1
            && (self.filter_id.is_empty() || self.filter_id == "none" || self.filter_intensity < 0.01)
            && self.redactions.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub format: String, // "jpeg" | "png" | "webp" | "bmp"
    #[serde(default = "default_quality")]
    pub quality: u8,
    #[serde(default)]
    pub resize_width: Option<u32>,
    #[serde(default)]
    pub resize_height: Option<u32>,
    #[serde(default = "default_mode")]
    pub mode: String, // "copy" | "overwrite" | "custom_path"
    #[serde(default)]
    pub target_path: Option<String>,
}

fn default_quality() -> u8 {
    92
}

fn default_mode() -> String {
    "copy".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub saved_path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn apply_filter(filter_id: &str, r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    match filter_id {
        "vivid" => {
            let sr = clamp01(lum + (r - lum) * 1.32);
            let sg = clamp01(lum + (g - lum) * 1.32);
            let sb = clamp01(lum + (b - lum) * 1.32);
            (
                clamp01((sr - 0.5) * 1.12 + 0.5),
                clamp01((sg - 0.5) * 1.12 + 0.5),
                clamp01((sb - 0.5) * 1.12 + 0.5),
            )
        }
        "dramatic" => {
            let cr = clamp01((r - 0.5) * 1.28 + 0.46);
            let cg = clamp01((g - 0.5) * 1.28 + 0.46);
            let cb = clamp01((b - 0.5) * 1.28 + 0.46);
            let clum = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
            (
                clamp01(clum + (cr - clum) * 0.72),
                clamp01(clum + (cg - clum) * 0.72),
                clamp01(clum + (cb - clum) * 0.72),
            )
        }
        "noir" => {
            let n = clamp01((lum - 0.5) * 1.38 + 0.48);
            (n, n, n)
        }
        "silver" => {
            let s = clamp01((lum - 0.5) * 1.12 + 0.53);
            (clamp01(s * 0.99), s, clamp01(s * 1.03))
        }
        "warm_cinema" => {
            let nr = clamp01(r * 1.08 + 0.03);
            let ng = clamp01(g * 1.01 + 0.01);
            let nb = clamp01(b * 0.88 - 0.02);
            (
                clamp01((nr - 0.5) * 1.08 + 0.5),
                clamp01((ng - 0.5) * 1.08 + 0.5),
                clamp01((nb - 0.5) * 1.08 + 0.5),
            )
        }
        "cool_studio" => {
            let nr = clamp01(r * 0.92 - 0.01);
            let ng = clamp01(g * 1.0);
            let nb = clamp01(b * 1.12 + 0.02);
            (
                clamp01((nr - 0.5) * 1.06 + 0.5),
                clamp01((ng - 0.5) * 1.06 + 0.5),
                clamp01((nb - 0.5) * 1.06 + 0.5),
            )
        }
        "film35" => {
            // Soft lifted shadows, warm highlights, subtle fade
            let lift = 0.045;
            let nr = clamp01(lift + r * 0.92 + 0.02);
            let ng = clamp01(lift + g * 0.90 + 0.01);
            let nb = clamp01(lift + b * 0.85);
            let flum = 0.2126 * nr + 0.7152 * ng + 0.0722 * nb;
            (
                clamp01(flum + (nr - flum) * 0.88),
                clamp01(flum + (ng - flum) * 0.88),
                clamp01(flum + (nb - flum) * 0.88),
            )
        }
        "sunset" => {
            (
                clamp01(r * 1.14 + 0.05),
                clamp01(g * 0.96 + 0.01),
                clamp01(b * 0.82 + 0.03),
            )
        }
        "emerald" => {
            (
                clamp01(r * 0.89),
                clamp01(g * 1.08 + 0.02),
                clamp01(b * 0.98 + 0.01),
            )
        }
        _ => (r, g, b),
    }
}

fn rotate_and_crop_inscribed(img: &RgbaImage, angle_deg: f32) -> RgbaImage {
    let w = img.width();
    let h = img.height();
    if w < 4 || h < 4 || angle_deg.abs() < 0.05 {
        return img.clone();
    }
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let abs_cos = cos_a.abs();
    let abs_sin = sin_a.abs();

    // Compute largest inscribed rectangle scale keeping aspect ratio
    let wf = w as f32;
    let hf = h as f32;
    let scale = (wf / (wf * abs_cos + hf * abs_sin)).min(hf / (wf * abs_sin + hf * abs_cos));
    let out_w = ((wf * scale).floor() as u32).max(1);
    let out_h = ((hf * scale).floor() as u32).max(1);

    let cx = wf * 0.5;
    let cy = hf * 0.5;
    let ocx = out_w as f32 * 0.5;
    let ocy = out_h as f32 * 0.5;

    let mut out = RgbaImage::new(out_w, out_h);
    let src_buf = img.as_raw();
    let sw = w as usize;
    let sh = h as usize;

    out.as_mut()
        .par_chunks_mut(out_w as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 - ocy;
            for x in 0..out_w as usize {
                let dx = x as f32 - ocx;
                let sx = (dx * cos_a + dy * sin_a + cx).clamp(0.0, (sw - 1) as f32);
                let sy = (-dx * sin_a + dy * cos_a + cy).clamp(0.0, (sh - 1) as f32);

                let x0 = sx.floor() as usize;
                let y0 = sy.floor() as usize;
                let x1 = (x0 + 1).min(sw - 1);
                let y1 = (y0 + 1).min(sh - 1);
                let fx = sx - x0 as f32;
                let fy = sy - y0 as f32;

                let i00 = (y0 * sw + x0) * 4;
                let i10 = (y0 * sw + x1) * 4;
                let i01 = (y1 * sw + x0) * 4;
                let i11 = (y1 * sw + x1) * 4;

                for c in 0..4 {
                    let top = src_buf[i00 + c] as f32 * (1.0 - fx) + src_buf[i10 + c] as f32 * fx;
                    let bot = src_buf[i01 + c] as f32 * (1.0 - fx) + src_buf[i11 + c] as f32 * fx;
                    row[x * 4 + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    out
}

fn parse_hex_color(hex: Option<&str>) -> [u8; 4] {
    if let Some(s) = hex {
        let h = s.trim().trim_start_matches('#');
        if h.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&h[0..2], 16),
                u8::from_str_radix(&h[2..4], 16),
                u8::from_str_radix(&h[4..6], 16),
            ) {
                return [r, g, b, 255];
            }
        }
    }
    [16, 16, 20, 255]
}

fn apply_redactions(img: &mut RgbaImage, redactions: &[RedactionBox]) {
    let img_w = img.width();
    let img_h = img.height();
    for r in redactions {
        let rx = (clamp01(r.x) * img_w as f32).floor() as u32;
        let ry = (clamp01(r.y) * img_h as f32).floor() as u32;
        let rw = ((clamp01(r.x + r.w) * img_w as f32).ceil() as u32).saturating_sub(rx);
        let rh = ((clamp01(r.y + r.h) * img_h as f32).ceil() as u32).saturating_sub(ry);
        if rw < 2 || rh < 2 || rx >= img_w || ry >= img_h {
            continue;
        }
        let rw = rw.min(img_w - rx);
        let rh = rh.min(img_h - ry);
        let strength = r.strength.clamp(0.1, 1.0);

        match r.kind.as_str() {
            "solid" => {
                let col = Rgba(parse_hex_color(r.color.as_deref()));
                for y in ry..ry + rh {
                    for x in rx..rx + rw {
                        img.put_pixel(x, y, col);
                    }
                }
            }
            "mosaic" => {
                let base_block = ((rw.min(rh) as f32) * (0.06 + strength * 0.14)).round() as u32;
                let block = base_block.clamp(6, 64);
                let mut by = ry;
                while by < ry + rh {
                    let bh = block.min(ry + rh - by);
                    let mut bx = rx;
                    while bx < rx + rw {
                        let bw = block.min(rx + rw - bx);
                        let (mut sr, mut sg, mut sb, mut sa, mut cnt) = (0u64, 0u64, 0u64, 0u64, 0u64);
                        for y in by..by + bh {
                            for x in bx..bx + bw {
                                let p = img.get_pixel(x, y);
                                sr += p[0] as u64;
                                sg += p[1] as u64;
                                sb += p[2] as u64;
                                sa += p[3] as u64;
                                cnt += 1;
                            }
                        }
                        if cnt > 0 {
                            let avg = Rgba([
                                (sr / cnt) as u8,
                                (sg / cnt) as u8,
                                (sb / cnt) as u8,
                                (sa / cnt) as u8,
                            ]);
                            for y in by..by + bh {
                                for x in bx..bx + bw {
                                    img.put_pixel(x, y, avg);
                                }
                            }
                        }
                        bx += block;
                    }
                    by += block;
                }
            }
            _ => {
                // blur
                let sub = imageops::crop_imm(img, rx, ry, rw, rh).to_image();
                let sigma = 3.0 + strength * 18.0 * ((img_w.max(img_h) as f32) / 1400.0).clamp(0.7, 2.2);
                let blurred = imageops::blur(&sub, sigma);
                imageops::overlay(img, &blurred, rx as i64, ry as i64);
            }
        }
    }
}

pub fn apply_recipe(mut img: DynamicImage, recipe: &EditRecipe) -> DynamicImage {
    // 1. 90-degree rotations
    let rot = ((recipe.rotate_90 % 360) + 360) % 360;
    img = match rot {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        _ => img,
    };

    // 2. Flips
    if recipe.flip_h {
        img = img.fliph();
    }
    if recipe.flip_v {
        img = img.flipv();
    }

    let mut rgba = img.to_rgba8();

    // 3. Fine straighten with inscribed auto-crop
    if recipe.straighten.abs() >= 0.05 {
        rgba = rotate_and_crop_inscribed(&rgba, recipe.straighten.clamp(-45.0, 45.0));
    }

    // 4. Crop
    if let Some(ref crop) = recipe.crop {
        let cx = clamp01(crop.x);
        let cy = clamp01(crop.y);
        let cw = clamp01(crop.w).min(1.0 - cx);
        let ch = clamp01(crop.h).min(1.0 - cy);
        if cw > 0.01 && ch > 0.01 && (cx > 0.001 || cy > 0.001 || cw < 0.999 || ch < 0.999) {
            let w = rgba.width() as f32;
            let h = rgba.height() as f32;
            let px = (cx * w).round() as u32;
            let py = (cy * h).round() as u32;
            let pw = ((cw * w).round() as u32).max(1).min(rgba.width().saturating_sub(px));
            let ph = ((ch * h).round() as u32).max(1).min(rgba.height().saturating_sub(py));
            if pw > 0 && ph > 0 {
                rgba = imageops::crop_imm(&rgba, px, py, pw, ph).to_image();
            }
        }
    }

    // 5. Color / Light / Filter adjustments in parallel
    let exposure_mul = 2.0_f32.powf(recipe.exposure.clamp(-100.0, 100.0) / 55.0);
    let contrast_mul = 1.0 + recipe.contrast.clamp(-100.0, 100.0) / 100.0 * 0.85;
    let bright_off = recipe.brightness.clamp(-100.0, 100.0) / 260.0;
    let highlights_amt = recipe.highlights.clamp(-100.0, 100.0) / 100.0 * 0.45;
    let shadows_amt = recipe.shadows.clamp(-100.0, 100.0) / 100.0 * 0.45;
    let sat_mul = 1.0 + recipe.saturation.clamp(-100.0, 100.0) / 100.0;
    let vib_amt = recipe.vibrance.clamp(-100.0, 100.0) / 100.0;
    let temp_amt = recipe.temperature.clamp(-100.0, 100.0) / 100.0 * 0.16;
    let tint_amt = recipe.tint.clamp(-100.0, 100.0) / 100.0 * 0.12;
    let filter_id = recipe.filter_id.as_str();
    let filter_mix = if filter_id.is_empty() || filter_id == "none" {
        0.0
    } else {
        recipe.filter_intensity.clamp(0.0, 1.0)
    };
    let vig_amt = recipe.vignette.clamp(0.0, 100.0) / 100.0;

    let needs_pixel_pass = (exposure_mul - 1.0).abs() > 0.001
        || (contrast_mul - 1.0).abs() > 0.001
        || bright_off.abs() > 0.001
        || highlights_amt.abs() > 0.001
        || shadows_amt.abs() > 0.001
        || (sat_mul - 1.0).abs() > 0.001
        || vib_amt.abs() > 0.001
        || temp_amt.abs() > 0.001
        || tint_amt.abs() > 0.001
        || filter_mix > 0.001
        || vig_amt > 0.001;

    if needs_pixel_pass {
        let w = rgba.width() as usize;
        let h = rgba.height() as usize;
        let wf = w.max(1) as f32;
        let hf = h.max(1) as f32;

        rgba.as_mut()
            .par_chunks_mut(w * 4)
            .enumerate()
            .for_each(|(y, row)| {
                let ny = (y as f32 / hf - 0.5) * 2.0;
                for x in 0..w {
                    let i = x * 4;
                    let mut r = row[i] as f32 / 255.0;
                    let mut g = row[i + 1] as f32 / 255.0;
                    let mut b = row[i + 2] as f32 / 255.0;

                    // Exposure & brightness
                    r *= exposure_mul;
                    g *= exposure_mul;
                    b *= exposure_mul;
                    r += bright_off;
                    g += bright_off;
                    b += bright_off;

                    // Shadows & highlights
                    let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
                    if shadows_amt.abs() > 0.001 {
                        let mask = (1.0 - lum) * (1.0 - lum);
                        let delta = shadows_amt * mask;
                        r += delta;
                        g += delta;
                        b += delta;
                    }
                    if highlights_amt.abs() > 0.001 {
                        let mask = lum * lum;
                        let delta = highlights_amt * mask;
                        r += delta;
                        g += delta;
                        b += delta;
                    }

                    // Contrast
                    r = (r - 0.5) * contrast_mul + 0.5;
                    g = (g - 0.5) * contrast_mul + 0.5;
                    b = (b - 0.5) * contrast_mul + 0.5;

                    // Temperature & tint
                    r += temp_amt;
                    b -= temp_amt;
                    g += tint_amt;

                    r = clamp01(r);
                    g = clamp01(g);
                    b = clamp01(b);

                    // Saturation & vibrance
                    let l2 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    let max_c = r.max(g).max(b);
                    let min_c = r.min(g).min(b);
                    let cur_sat = max_c - min_c;
                    let effective_sat = sat_mul * (1.0 + vib_amt * (1.0 - cur_sat));
                    r = clamp01(l2 + (r - l2) * effective_sat);
                    g = clamp01(l2 + (g - l2) * effective_sat);
                    b = clamp01(l2 + (b - l2) * effective_sat);

                    // Filter preset blend
                    if filter_mix > 0.001 {
                        let (fr, fg, fb) = apply_filter(filter_id, r, g, b);
                        r = r + (fr - r) * filter_mix;
                        g = g + (fg - g) * filter_mix;
                        b = b + (fb - b) * filter_mix;
                    }

                    // Vignette
                    if vig_amt > 0.001 {
                        let nx = (x as f32 / wf - 0.5) * 2.0;
                        let dist = (nx * nx + ny * ny).sqrt();
                        let falloff = ((dist - 0.45) / 1.05).clamp(0.0, 1.0);
                        let mul = 1.0 - vig_amt * 0.72 * falloff * falloff;
                        r *= mul;
                        g *= mul;
                        b *= mul;
                    }

                    row[i] = (clamp01(r) * 255.0).round() as u8;
                    row[i + 1] = (clamp01(g) * 255.0).round() as u8;
                    row[i + 2] = (clamp01(b) * 255.0).round() as u8;
                }
            });
    }

    // 6. Sharpness (light unsharp mask)
    if recipe.sharpness > 0.5 {
        let amt = (recipe.sharpness.clamp(0.0, 100.0) / 100.0) * 1.15;
        let blurred = imageops::blur(&rgba, 1.15);
        let stride = rgba.width() as usize * 4;
        rgba.as_mut()
            .par_chunks_mut(stride)
            .zip(blurred.as_raw().par_chunks(stride))
            .for_each(|(row, brow)| {
                for i in (0..row.len()).step_by(4) {
                    for c in 0..3 {
                        let o = row[i + c] as f32;
                        let bl = brow[i + c] as f32;
                        row[i + c] = (o + (o - bl) * amt).round().clamp(0.0, 255.0) as u8;
                    }
                }
            });
    }

    // 7. Redactions (blur / mosaic / solid)
    if !recipe.redactions.is_empty() {
        apply_redactions(&mut rgba, &recipe.redactions);
    }

    DynamicImage::ImageRgba8(rgba)
}

pub fn auto_enhance_recipe(path: &Path) -> Result<EditRecipe, String> {
    let img = open_oriented(path)?;
    let sample = img.thumbnail(160, 160).to_rgb8();
    let mut lums: Vec<f32> = Vec::with_capacity((sample.width() * sample.height()) as usize);
    let mut sat_sum = 0.0_f32;
    let mut r_sum = 0.0_f32;
    let mut b_sum = 0.0_f32;
    let count = (sample.width() * sample.height()).max(1) as f32;

    for p in sample.pixels() {
        let r = p[0] as f32 / 255.0;
        let g = p[1] as f32 / 255.0;
        let b = p[2] as f32 / 255.0;
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        lums.push(lum);
        sat_sum += r.max(g).max(b) - r.min(g).min(b);
        r_sum += r;
        b_sum += b;
    }

    lums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = lums.len();
    let p05 = lums[(n as f32 * 0.05) as usize];
    let p50 = lums[n / 2];
    let p95 = lums[((n as f32 * 0.95) as usize).min(n - 1)];
    let dynamic_range = p95 - p05;
    let avg_sat = sat_sum / count;
    let rb_diff = (r_sum - b_sum) / count;

    let mut recipe = EditRecipe::default();
    if p50 < 0.44 {
        recipe.exposure = ((0.46 - p50) * 58.0).clamp(0.0, 28.0);
    } else if p50 > 0.62 {
        recipe.exposure = ((0.56 - p50) * 45.0).clamp(-22.0, 0.0);
    }
    if p05 < 0.08 && p50 < 0.50 {
        recipe.shadows = ((0.14 - p05) * 180.0).clamp(0.0, 32.0);
    }
    if p95 > 0.94 {
        recipe.highlights = -((p95 - 0.88) * 160.0).clamp(0.0, 28.0);
    }
    if dynamic_range < 0.72 {
        recipe.contrast = ((0.80 - dynamic_range) * 55.0).clamp(6.0, 26.0);
    } else {
        recipe.contrast = 8.0;
    }
    if avg_sat < 0.28 {
        recipe.vibrance = ((0.32 - avg_sat) * 110.0).clamp(8.0, 30.0);
    } else {
        recipe.vibrance = 10.0;
    }
    if rb_diff.abs() > 0.12 {
        recipe.temperature = (-rb_diff * 40.0).clamp(-18.0, 18.0);
    }
    recipe.sharpness = 12.0;

    Ok(recipe)
}

pub fn encode_image(img: &DynamicImage, format: &str, quality: u8) -> Result<Vec<u8>, String> {
    let q = quality.clamp(10, 100);
    let mut out = Vec::new();
    match format.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => {
            let rgb = img.to_rgb8();
            let mut enc = JpegEncoder::new_with_quality(&mut out, q);
            enc.encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("Falha ao codificar JPEG: {e}"))?;
        }
        "png" => {
            let mut cursor = Cursor::new(&mut out);
            img.write_to(&mut cursor, ImageFormat::Png)
                .map_err(|e| format!("Falha ao codificar PNG: {e}"))?;
        }
        "webp" => {
            let rgba = img.to_rgba8();
            let enc = WebPEncoder::new_lossless(&mut out);
            enc.encode(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|e| format!("Falha ao codificar WebP: {e}"))?;
        }
        "bmp" => {
            let mut cursor = Cursor::new(&mut out);
            img.write_to(&mut cursor, ImageFormat::Bmp)
                .map_err(|e| format!("Falha ao codificar BMP: {e}"))?;
        }
        other => return Err(format!("Formato não suportado: {other}")),
    }
    Ok(out)
}

fn maybe_resize(img: DynamicImage, w: Option<u32>, h: Option<u32>) -> DynamicImage {
    match (w, h) {
        (Some(tw), Some(th)) if tw > 0 && th > 0 => {
            if tw == img.width() && th == img.height() {
                img
            } else {
                img.resize_exact(tw, th, FilterType::Lanczos3)
            }
        }
        (Some(tw), None) if tw > 0 => {
            let ratio = tw as f64 / img.width().max(1) as f64;
            let th = (img.height() as f64 * ratio).round().max(1.0) as u32;
            img.resize_exact(tw, th, FilterType::Lanczos3)
        }
        (None, Some(th)) if th > 0 => {
            let ratio = th as f64 / img.height().max(1) as f64;
            let tw = (img.width() as f64 * ratio).round().max(1.0) as u32;
            img.resize_exact(tw, th, FilterType::Lanczos3)
        }
        _ => img,
    }
}

pub fn format_extension(format: &str) -> &'static str {
    match format.to_ascii_lowercase().as_str() {
        "png" => "png",
        "webp" => "webp",
        "bmp" => "bmp",
        _ => "jpg",
    }
}

pub fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = dir.join(format!("{stem}.{ext}"));
    if !candidate.exists() {
        return candidate;
    }
    for idx in 1..10_000 {
        let next = dir.join(format!("{stem}_{idx}.{ext}"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}_export.{ext}"))
}

pub fn estimate_export_size(
    path: &Path,
    recipe: &EditRecipe,
    opts: &ExportOptions,
) -> Result<u64, String> {
    let img = open_oriented(path)?;
    let edited = apply_recipe(img, recipe);
    let resized = maybe_resize(edited, opts.resize_width, opts.resize_height);
    let bytes = encode_image(&resized, &opts.format, opts.quality)?;
    Ok(bytes.len() as u64)
}

pub fn export_edited(
    path: &Path,
    recipe: &EditRecipe,
    opts: &ExportOptions,
) -> Result<ExportResult, String> {
    let img = open_oriented(path)?;
    let edited = apply_recipe(img, recipe);
    let resized = maybe_resize(edited, opts.resize_width, opts.resize_height);
    let width = resized.width();
    let height = resized.height();
    let bytes = encode_image(&resized, &opts.format, opts.quality)?;

    let ext = format_extension(&opts.format);
    let target = match opts.mode.as_str() {
        "overwrite" => path.to_path_buf(),
        "custom_path" => {
            if let Some(ref tp) = opts.target_path {
                PathBuf::from(tp)
            } else {
                let parent = path.parent().unwrap_or_else(|| Path::new("."));
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("imagem");
                unique_output_path(parent, &format!("{stem}_editada"), ext)
            }
        }
        _ => {
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("imagem");
            unique_output_path(parent, &format!("{stem}_editada"), ext)
        }
    };

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Falha ao criar pasta de saída: {e}"))?;
    }
    fs::write(&target, &bytes).map_err(|e| format!("Falha ao gravar imagem: {e}"))?;

    Ok(ExportResult {
        saved_path: target.to_string_lossy().to_string(),
        width,
        height,
        size_bytes: bytes.len() as u64,
    })
}

pub fn copy_edited_to_clipboard(path: &Path, recipe: &EditRecipe) -> Result<(), String> {
    let img = open_oriented(path)?;
    let edited = apply_recipe(img, recipe).to_rgba8();
    let width = edited.width() as usize;
    let height = edited.height() as usize;
    let bytes = edited.into_raw();
    let mut clipboard = Clipboard::new().map_err(|e| format!("Falha ao abrir área de transferência: {e}"))?;
    clipboard
        .set_image(ImageData {
            width,
            height,
            bytes: Cow::Owned(bytes),
        })
        .map_err(|e| format!("Falha ao copiar imagem: {e}"))?;
    Ok(())
}

pub fn quick_rotate_file(path: &Path, clockwise: bool) -> Result<(u32, u32, u64), String> {
    let img = open_oriented(path)?;
    let rotated = if clockwise { img.rotate90() } else { img.rotate270() };
    let w = rotated.width();
    let h = rotated.height();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    let fmt = match ext.as_str() {
        "png" => "png",
        "webp" => "webp",
        "bmp" => "bmp",
        _ => "jpeg",
    };
    let bytes = encode_image(&rotated, fmt, 94)?;
    let tmp = path.with_extension(format!("{}.rot.tmp", std::process::id()));
    fs::write(&tmp, &bytes).map_err(|e| format!("Falha ao gravar imagem girada: {e}"))?;
    fs::rename(&tmp, path).or_else(|_| {
        fs::write(path, &bytes)
    }).map_err(|e| format!("Falha ao atualizar imagem: {e}"))?;
    let _ = fs::remove_file(&tmp);

    let modified_ms = fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Ok((w, h, modified_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn quick_rotate_swaps_dimensions() {
        let dir = std::env::temp_dir().join("miraciel_test_qrot");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rect.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(80, 40, Rgb([10, 132, 255])));
        img.save(&file).unwrap();

        let (w, h, ms) = quick_rotate_file(&file, true).unwrap();
        assert_eq!(w, 40);
        assert_eq!(h, 80);
        assert!(ms > 0);

        let reopened = image::open(&file).unwrap();
        assert_eq!(reopened.width(), 40);
        assert_eq!(reopened.height(), 80);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recipe_identity_and_pipeline() {
        let mut r = EditRecipe::default();
        assert!(r.is_identity());

        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 60, Rgb([90, 110, 130])));
        r.rotate_90 = 90;
        r.exposure = 20.0;
        r.filter_id = "vivid".to_string();
        r.redactions.push(RedactionBox {
            kind: "solid".to_string(),
            x: 0.2,
            y: 0.2,
            w: 0.4,
            h: 0.4,
            strength: 0.8,
            color: Some("#FF0000".to_string()),
        });
        assert!(!r.is_identity());

        let out = apply_recipe(img, &r);
        assert_eq!(out.width(), 60);
        assert_eq!(out.height(), 100);

        let jpg = encode_image(&out, "jpeg", 90).unwrap();
        assert_eq!(&jpg[0..2], &[0xFF, 0xD8]);
        let webp = encode_image(&out, "webp", 90).unwrap();
        assert_eq!(&webp[0..4], b"RIFF");
    }

    #[test]
    fn straighten_produces_valid_image() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(200, 120, Rgb([50, 100, 150])));
        let mut r = EditRecipe::default();
        r.straighten = 7.5;
        let out = apply_recipe(img, &r);
        assert!(out.width() > 100 && out.width() < 200);
        assert!(out.height() > 60 && out.height() < 120);
    }

    #[test]
    fn export_creates_copy_file() {
        let dir = std::env::temp_dir().join("miraciel_test_export");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("orig.png");
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 48, Rgb([10, 132, 255])));
        img.save(&src).unwrap();

        let mut recipe = EditRecipe::default();
        recipe.filter_id = "noir".to_string();
        let res = export_edited(
            &src,
            &recipe,
            &ExportOptions {
                format: "jpeg".to_string(),
                quality: 88,
                resize_width: Some(32),
                resize_height: None,
                mode: "copy".to_string(),
                target_path: None,
            },
        )
        .unwrap();
        assert_eq!(res.width, 32);
        assert_eq!(res.height, 24);
        assert!(Path::new(&res.saved_path).exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
