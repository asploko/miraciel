use crate::editor::EditRecipe;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub favorites: HashSet<String>,
    #[serde(default)]
    pub recipes: HashMap<String, EditRecipe>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_thumb_size")]
    pub thumb_size: u32,
    #[serde(default = "default_sort_by")]
    pub sort_by: String,
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_thumb_size() -> u32 {
    210
}

fn default_sort_by() -> String {
    "date_desc".to_string()
}

fn default_view_mode() -> String {
    "folders".to_string()
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            roots: default_roots(),
            favorites: HashSet::new(),
            recipes: HashMap::new(),
            theme: default_theme(),
            thumb_size: default_thumb_size(),
            sort_by: default_sort_by(),
            view_mode: default_view_mode(),
        }
    }
}

pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let trimmed = raw.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{}\\", trimmed).to_lowercase()
    } else if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

pub fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let raw = if let Some(s) = raw.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{s}")
    } else if let Some(s) = raw.strip_prefix("\\\\?\\") {
        s.to_string()
    } else {
        raw
    };
    let trimmed = raw.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{}\\", trimmed)
    } else {
        trimmed.to_string()
    }
}

pub fn default_roots() -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    let candidates = [dirs::picture_dir(), dirs::download_dir(), dirs::desktop_dir()];
    for candidate in candidates.into_iter().flatten() {
        if candidate.is_dir() {
            let s = normalize_display_path(&candidate);
            if !roots.iter().any(|r| r.eq_ignore_ascii_case(&s)) {
                roots.push(s);
            }
        }
    }
    roots
}

pub fn app_data_dir() -> PathBuf {
    dirs::config_dir()
        .or_else(dirs::data_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("Miraciel")
}

pub fn state_file_path() -> PathBuf {
    app_data_dir().join("state.json")
}

impl AppState {
    pub fn load() -> Self {
        let path = state_file_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<AppState>(&content) {
                parsed.roots.retain(|r| Path::new(r).is_dir());
                if parsed.roots.is_empty() {
                    parsed.roots = default_roots();
                }
                if parsed.theme != "dark" && parsed.theme != "light" {
                    parsed.theme = default_theme();
                }
                if parsed.thumb_size < 110 || parsed.thumb_size > 420 {
                    parsed.thumb_size = default_thumb_size();
                }
                return parsed;
            }
        }
        let fresh = Self::default();
        let _ = fresh.save();
        fresh
    }

    pub fn save(&self) -> Result<(), String> {
        let path = state_file_path();
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Falha ao criar pasta de configuração: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Falha ao serializar estado: {e}"))?;
        let tmp = path.with_extension(format!("{}.json.tmp", std::process::id()));
        fs::write(&tmp, json).map_err(|e| format!("Falha ao gravar arquivo temporário: {e}"))?;
        fs::rename(&tmp, path).or_else(|_| {
            let _ = fs::remove_file(path);
            fs::rename(&tmp, path)
        }).map_err(|e| format!("Falha ao salvar estado: {e}"))?;
        Ok(())
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.contains(&normalize_path_key(path))
    }

    pub fn toggle_favorite(&mut self, path: &Path) -> bool {
        let key = normalize_path_key(path);
        if self.favorites.remove(&key) {
            false
        } else {
            self.favorites.insert(key);
            true
        }
    }

    pub fn has_recipe(&self, path: &Path) -> bool {
        self.recipes
            .get(&normalize_path_key(path))
            .map(|r| !r.is_identity())
            .unwrap_or(false)
    }

    pub fn get_recipe(&self, path: &Path) -> EditRecipe {
        self.recipes
            .get(&normalize_path_key(path))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_recipe(&mut self, path: &Path, recipe: EditRecipe) {
        let key = normalize_path_key(path);
        if recipe.is_identity() {
            self.recipes.remove(&key);
        } else {
            self.recipes.insert(key, recipe);
        }
    }

    pub fn add_root(&mut self, path: &Path) -> Result<String, String> {
        if !path.is_dir() {
            return Err("O caminho informado não é uma pasta válida.".to_string());
        }
        let display = normalize_display_path(path);
        let key = normalize_path_key(path);
        if !self.roots.iter().any(|r| normalize_path_key(Path::new(r)) == key) {
            self.roots.push(display.clone());
        }
        Ok(display)
    }

    pub fn remove_root(&mut self, path: &Path) -> bool {
        let key = normalize_path_key(path);
        let before = self.roots.len();
        self.roots.retain(|r| normalize_path_key(Path::new(r)) != key);
        self.roots.len() != before
    }

    pub fn remap_path(&mut self, old_path: &Path, new_path: &Path) {
        let old_key = normalize_path_key(old_path);
        let new_key = normalize_path_key(new_path);
        if old_key == new_key {
            return;
        }
        if self.favorites.remove(&old_key) {
            self.favorites.insert(new_key.clone());
        }
        if let Some(recipe) = self.recipes.remove(&old_key) {
            self.recipes.insert(new_key, recipe);
        }
    }

    pub fn remove_path_metadata(&mut self, path: &Path) {
        let key = normalize_path_key(path);
        self.favorites.remove(&key);
        self.recipes.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_favorite_and_remap_path() {
        let mut st = AppState {
            roots: vec![],
            favorites: HashSet::new(),
            recipes: HashMap::new(),
            theme: "dark".to_string(),
            thumb_size: 210,
            sort_by: "date_desc".to_string(),
            view_mode: "folders".to_string(),
        };
        let old_p = Path::new("C:\\Fotos\\A.jpg");
        let new_p = Path::new("C:\\Fotos\\B.jpg");
        assert!(!st.is_favorite(old_p));
        assert!(st.toggle_favorite(old_p));
        assert!(st.is_favorite(Path::new("c:/fotos/a.jpg")));

        let mut recipe = EditRecipe::default();
        recipe.exposure = 15.0;
        st.set_recipe(old_p, recipe);
        assert!(st.has_recipe(old_p));

        st.remap_path(old_p, new_p);
        assert!(!st.is_favorite(old_p));
        assert!(st.is_favorite(new_p));
        assert!(!st.has_recipe(old_p));
        assert!(st.has_recipe(new_p));
        assert_eq!(st.get_recipe(new_p).exposure, 15.0);
    }
}
