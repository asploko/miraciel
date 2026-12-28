use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    ".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff", ".ico",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefaultAppStatus {
    pub is_registered: bool,
    pub is_default_jpg: bool,
    pub is_default_png: bool,
    pub exe_path: String,
}

pub fn strip_unc_prefix(path_str: &str) -> String {
    if let Some(stripped) = path_str.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{stripped}")
    } else if let Some(stripped) = path_str.strip_prefix("\\\\?\\") {
        stripped.to_string()
    } else {
        path_str.to_string()
    }
}

pub fn current_exe_clean() -> String {
    std::env::current_exe()
        .map(|p| strip_unc_prefix(&p.to_string_lossy()))
        .unwrap_or_default()
}

pub fn open_command_for_exe(exe_path: &str) -> String {
    format!("\"{exe_path}\" \"%1\"")
}

pub fn icon_ref_for_exe(exe_path: &str) -> String {
    format!("{exe_path},0")
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    };
    use windows::Win32::UI::Shell::{SHChangeNotify, ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_hkcu_string(subkey: &str, value_name: Option<&str>) -> Option<String> {
        let sk = to_wide_null(subkey);
        let vn = value_name.map(to_wide_null);
        let vn_ptr = vn
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());

        let mut buf = vec![0u16; 512];
        let mut size_bytes = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(sk.as_ptr()),
                vn_ptr,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size_bytes),
            )
        };
        if status.is_ok() {
            let char_len = (size_bytes as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..char_len]).trim_end_matches('\0').to_string())
        } else {
            None
        }
    }

    fn write_hkcu_string(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
        let sk = to_wide_null(subkey);
        let vn = value_name.map(to_wide_null);
        let vn_ptr = vn
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let wide_data = to_wide_null(data);
        let byte_slice = unsafe {
            std::slice::from_raw_parts(wide_data.as_ptr() as *const u8, wide_data.len() * 2)
        };

        let mut hkey = HKEY::default();
        let res = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sk.as_ptr()),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
        };
        if res.is_err() {
            return Err(format!("Não foi possível criar chave de registro: {subkey}"));
        }

        let set_res = unsafe { RegSetValueExW(hkey, vn_ptr, 0, REG_SZ, Some(byte_slice)) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if set_res.is_err() {
            return Err(format!("Não foi possível gravar valor de registro em: {subkey}"));
        }
        Ok(())
    }

    pub fn get_status() -> DefaultAppStatus {
        let exe_path = current_exe_clean();
        let reg_cap = read_hkcu_string("Software\\RegisteredApplications", Some("Miraciel"));
        let cmd = read_hkcu_string("Software\\Classes\\Miraciel.Image\\shell\\open\\command", None);
        let is_registered = reg_cap.is_some()
            && cmd
                .as_deref()
                .map(|c| c.to_lowercase().contains("miraciel"))
                .unwrap_or(false);

        let is_default_jpg = read_hkcu_string(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.jpg\\UserChoice",
            Some("ProgId"),
        )
        .map(|p| p.eq_ignore_ascii_case("Miraciel.Image"))
        .unwrap_or(false);

        let is_default_png = read_hkcu_string(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.png\\UserChoice",
            Some("ProgId"),
        )
        .map(|p| p.eq_ignore_ascii_case("Miraciel.Image"))
        .unwrap_or(false);

        DefaultAppStatus {
            is_registered,
            is_default_jpg,
            is_default_png,
            exe_path,
        }
    }

    pub fn open_settings_page() -> Result<(), String> {
        let target = HSTRING::from("ms-settings:defaultapps?registeredAppUser=Miraciel");
        let r = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL) };
        if (r.0 as isize) <= 32 {
            let fallback = HSTRING::from("ms-settings:defaultapps");
            let r2 = unsafe { ShellExecuteW(None, w!("open"), &fallback, None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL) };
            if (r2.0 as isize) <= 32 {
                return Err("Não foi possível abrir as Configurações do Windows.".to_string());
            }
        }
        Ok(())
    }

    pub fn register_and_open_settings() -> Result<DefaultAppStatus, String> {
        let exe_path = current_exe_clean();
        if exe_path.is_empty() || !Path::new(&exe_path).exists() {
            return Err("Não foi possível localizar o executável do Miraciel.".to_string());
        }
        let open_cmd = open_command_for_exe(&exe_path);
        let icon_ref = icon_ref_for_exe(&exe_path);

        // ProgID principal
        write_hkcu_string("Software\\Classes\\Miraciel.Image", None, "Imagem do Miraciel")?;
        write_hkcu_string("Software\\Classes\\Miraciel.Image\\DefaultIcon", None, &icon_ref)?;
        write_hkcu_string(
            "Software\\Classes\\Miraciel.Image\\shell\\open\\command",
            None,
            &open_cmd,
        )?;

        // Registro em Applications\miraciel.exe ("Abrir com...")
        write_hkcu_string(
            "Software\\Classes\\Applications\\miraciel.exe",
            Some("FriendlyAppName"),
            "Miraciel",
        )?;
        write_hkcu_string(
            "Software\\Classes\\Applications\\miraciel.exe\\DefaultIcon",
            None,
            &icon_ref,
        )?;
        write_hkcu_string(
            "Software\\Classes\\Applications\\miraciel.exe\\shell\\open\\command",
            None,
            &open_cmd,
        )?;

        // Capabilities & FileAssociations
        write_hkcu_string(
            "Software\\Miraciel\\Capabilities",
            Some("ApplicationName"),
            "Miraciel",
        )?;
        write_hkcu_string(
            "Software\\Miraciel\\Capabilities",
            Some("ApplicationDescription"),
            "Miraciel — Visualizador e estúdio minimalista de imagens",
        )?;
        write_hkcu_string(
            "Software\\Miraciel\\Capabilities",
            Some("ApplicationIcon"),
            &icon_ref,
        )?;

        for ext in SUPPORTED_EXTENSIONS {
            write_hkcu_string(
                "Software\\Classes\\Applications\\miraciel.exe\\SupportedTypes",
                Some(ext),
                "",
            )?;
            write_hkcu_string(
                &format!("Software\\Classes\\{ext}\\OpenWithProgids"),
                Some("Miraciel.Image"),
                "",
            )?;
            write_hkcu_string(
                "Software\\Miraciel\\Capabilities\\FileAssociations",
                Some(ext),
                "Miraciel.Image",
            )?;
        }

        write_hkcu_string(
            "Software\\RegisteredApplications",
            Some("Miraciel"),
            "Software\\Miraciel\\Capabilities",
        )?;

        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }

        let _ = open_settings_page();
        Ok(get_status())
    }
}

pub fn get_default_app_status() -> DefaultAppStatus {
    #[cfg(windows)]
    {
        win_impl::get_status()
    }
    #[cfg(not(windows))]
    {
        DefaultAppStatus {
            is_registered: false,
            is_default_jpg: false,
            is_default_png: false,
            exe_path: current_exe_clean(),
        }
    }
}

pub fn register_as_default_app() -> Result<DefaultAppStatus, String> {
    #[cfg(windows)]
    {
        win_impl::register_and_open_settings()
    }
    #[cfg(not(windows))]
    {
        Err("Registro de aplicativo padrão disponível apenas no Windows.".to_string())
    }
}

pub fn open_windows_default_apps() -> Result<(), String> {
    #[cfg(windows)]
    {
        win_impl::open_settings_page()
    }
    #[cfg(not(windows))]
    {
        Err("Configurações disponíveis apenas no Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_command_and_strips_unc() {
        assert_eq!(strip_unc_prefix("\\\\?\\C:\\Fotos\\a.jpg"), "C:\\Fotos\\a.jpg");
        assert_eq!(
            strip_unc_prefix("\\\\?\\UNC\\srv\\share\\a.jpg"),
            "\\\\srv\\share\\a.jpg"
        );
        assert_eq!(
            open_command_for_exe("C:\\Apps\\miraciel.exe"),
            "\"C:\\Apps\\miraciel.exe\" \"%1\""
        );
        assert_eq!(
            icon_ref_for_exe("C:\\Apps\\miraciel.exe"),
            "C:\\Apps\\miraciel.exe,0"
        );
    }

    #[test]
    fn reads_default_app_status_without_error() {
        let st = get_default_app_status();
        assert!(!st.exe_path.is_empty());
    }
}
