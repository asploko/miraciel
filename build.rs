use std::fs;
use std::path::{Path, PathBuf};

fn find_webview2_loader(build_dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(build_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("webview2-com-sys") {
            continue;
        }
        let path = entry.path();
        // Classic layout: build/webview2-com-sys-<hash>/out/<arch>/WebView2Loader.dll
        let direct = path.join("out").join(arch_dir).join("WebView2Loader.dll");
        if direct.is_file() {
            return Some(direct);
        }
        // New Cargo layout: build/webview2-com-sys/<hash>/out/<arch>/WebView2Loader.dll
        if let Ok(subs) = fs::read_dir(&path) {
            for sub in subs.flatten() {
                let nested = sub.path().join("out").join(arch_dir).join("WebView2Loader.dll");
                if nested.is_file() {
                    return Some(nested);
                }
            }
        }
    }
    None
}

fn copy_webview2_loader() {
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let out_path = PathBuf::from(out_dir);
    let Some(build_dir) = out_path
        .ancestors()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("build"))
    else {
        return;
    };
    let Some(profile_dir) = build_dir.parent() else {
        return;
    };
    let arch_dir = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    if let Some(dll) = find_webview2_loader(build_dir, arch_dir) {
        let dest = profile_dir.join("WebView2Loader.dll");
        let _ = fs::copy(dll, dest);
    }
}

fn main() {
    println!("cargo:rerun-if-changed=assets/miraciel.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/miraciel.ico");
        res.set("ProductName", "Miraciel");
        res.set("FileDescription", "Miraciel — Galeria e Estúdio de Fotos");
        res.compile().expect("failed to embed Miraciel icon into exe");
        copy_webview2_loader();
    }
}
