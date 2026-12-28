use crate::metadata::open_oriented;
use crate::state::normalize_display_path;
use arboard::{Clipboard, ImageData};
use rfd::FileDialog;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn pick_folder(title: &str) -> Option<String> {
    FileDialog::new()
        .set_title(title)
        .pick_folder()
        .map(|p| normalize_display_path(&p))
}

pub fn pick_save_file(default_name: &str, ext: &str) -> Option<String> {
    FileDialog::new()
        .set_title("Salvar imagem")
        .set_file_name(default_name)
        .add_filter("Imagem", &[ext])
        .save_file()
        .map(|p| normalize_display_path(&p))
}

fn validate_windows_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("O nome não pode ficar vazio.".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Nome inválido.".to_string());
    }
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    if trimmed.chars().any(|c| invalid.contains(&c)) {
        return Err("O nome contém caracteres não permitidos pelo Windows.".to_string());
    }
    Ok(trimmed.to_string())
}

fn unique_dest_path(dest_dir: &Path, file_name: &str) -> PathBuf {
    let first = dest_dir.join(file_name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("arquivo");
    let ext = p.extension().and_then(|e| e.to_str());
    for i in 1..10_000 {
        let next_name = match ext {
            Some(e) => format!("{stem}_{i}.{e}"),
            None => format!("{stem}_{i}"),
        };
        let candidate = dest_dir.join(next_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dest_dir.join(format!("{stem}_copia"))
}

pub fn create_folder(parent: &Path, name: &str) -> Result<String, String> {
    if !parent.is_dir() {
        return Err("A pasta de destino não existe.".to_string());
    }
    let valid = validate_windows_name(name)?;
    let target = parent.join(&valid);
    if target.exists() {
        return Err("Já existe uma pasta ou arquivo com esse nome.".to_string());
    }
    fs::create_dir(&target).map_err(|e| format!("Não foi possível criar a pasta: {e}"))?;
    Ok(normalize_display_path(&target))
}

pub fn move_files(paths: &[String], dest_dir: &Path) -> Result<Vec<(String, String)>, String> {
    if !dest_dir.is_dir() {
        return Err("A pasta de destino não existe.".to_string());
    }
    let mut moved = Vec::new();
    for src_str in paths {
        let src = Path::new(src_str);
        if !src.is_file() {
            continue;
        }
        let Some(fname) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(parent) = src.parent() {
            if parent.to_string_lossy().eq_ignore_ascii_case(&dest_dir.to_string_lossy()) {
                continue;
            }
        }
        let dest = unique_dest_path(dest_dir, fname);
        if fs::rename(src, &dest).is_err() {
            // Cross-volume fallback
            fs::copy(src, &dest).map_err(|e| format!("Falha ao copiar {fname}: {e}"))?;
            fs::remove_file(src).map_err(|e| format!("Falha ao remover original {fname}: {e}"))?;
        }
        moved.push((normalize_display_path(src), normalize_display_path(&dest)));
    }
    Ok(moved)
}

pub fn copy_files(paths: &[String], dest_dir: &Path) -> Result<Vec<String>, String> {
    if !dest_dir.is_dir() {
        return Err("A pasta de destino não existe.".to_string());
    }
    let mut copied = Vec::new();
    for src_str in paths {
        let src = Path::new(src_str);
        if !src.is_file() {
            continue;
        }
        let Some(fname) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let dest = unique_dest_path(dest_dir, fname);
        fs::copy(src, &dest).map_err(|e| format!("Falha ao copiar {fname}: {e}"))?;
        copied.push(normalize_display_path(&dest));
    }
    Ok(copied)
}

pub fn rename_file(path: &Path, new_name: &str) -> Result<String, String> {
    if !path.is_file() {
        return Err("Arquivo não encontrado.".to_string());
    }
    let valid = validate_windows_name(new_name)?;
    let parent = path.parent().ok_or_else(|| "Pasta pai inválida.".to_string())?;
    let orig_ext = path.extension().and_then(|e| e.to_str());
    let final_name = if Path::new(&valid).extension().is_none() {
        if let Some(ext) = orig_ext {
            format!("{valid}.{ext}")
        } else {
            valid
        }
    } else {
        valid
    };

    let target = parent.join(&final_name);
    if target.exists() && !target.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy()) {
        return Err("Já existe um arquivo com esse nome nesta pasta.".to_string());
    }
    fs::rename(path, &target).map_err(|e| format!("Falha ao renomear: {e}"))?;
    Ok(normalize_display_path(&target))
}

pub fn trash_files(paths: &[String]) -> Result<usize, String> {
    let existing: Vec<PathBuf> = paths
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
    if existing.is_empty() {
        return Ok(0);
    }
    let count = existing.len();
    trash::delete_all(&existing).map_err(|e| format!("Falha ao enviar para a Lixeira: {e}"))?;
    Ok(count)
}

pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Falha ao abrir Explorer: {e}"))?;
    } else {
        Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| format!("Falha ao abrir Explorer: {e}"))?;
    }
    Ok(())
}

pub fn copy_image_to_clipboard(path: &Path) -> Result<(), String> {
    let img = open_oriented(path)?.to_rgba8();
    let width = img.width() as usize;
    let height = img.height() as usize;
    let bytes = img.into_raw();
    let mut clipboard = Clipboard::new().map_err(|e| format!("Falha ao acessar clipboard: {e}"))?;
    clipboard
        .set_image(ImageData {
            width,
            height,
            bytes: Cow::Owned(bytes),
        })
        .map_err(|e| format!("Falha ao copiar imagem: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_folder_moves_copies_and_renames() {
        let base = std::env::temp_dir().join("miraciel_test_ops");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let sub = create_folder(&base, "Destino").unwrap();
        let src = base.join("foto.png");
        fs::write(&src, b"fake").unwrap();

        let copied = copy_files(&[src.to_string_lossy().to_string()], Path::new(&sub)).unwrap();
        assert_eq!(copied.len(), 1);
        assert!(Path::new(&copied[0]).exists());

        let renamed = rename_file(Path::new(&copied[0]), "nova_foto").unwrap();
        assert!(renamed.ends_with("nova_foto.png"));
        assert!(Path::new(&renamed).exists());

        let moved = move_files(&[src.to_string_lossy().to_string()], Path::new(&sub)).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(Path::new(&moved[0].1).exists());
        assert!(!src.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
