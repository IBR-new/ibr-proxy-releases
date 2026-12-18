#[cfg(windows)]
pub fn scan_windows_apps() -> Vec<super::ScannedApp> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use directories::BaseDirs;
    use ibr_proxy_shared::models::AppSource;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use walkdir::WalkDir;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;

    use super::{build_selected_app, fnv1a_64, ScannedApp};

    let cache_dir = BaseDirs::new()
        .map(|b| b.cache_dir().join("su.increase.ibr-proxy").join("icons"))
        .unwrap_or_else(|| std::env::temp_dir().join("ibr-proxy-icons"));
    let _ = std::fs::create_dir_all(&cache_dir);

    let mut by_exe: HashMap<String, (String, PathBuf)> = HashMap::new();

    // 1. Scan Start Menu `.lnk` shortcuts (fast pure-Rust MS-SHLLINK parser)
    let mut start_menu_dirs = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        start_menu_dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        start_menu_dirs.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    for dir in start_menu_dirs {
        if !dir.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&dir).max_depth(4).into_iter().flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_lnk = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false);
            if !is_lnk {
                continue;
            }
            let display_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if display_name.is_empty() || is_excluded_name(&display_name) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(path) {
                if let Some(target) = parse_lnk_target(&bytes) {
                    let target_path = PathBuf::from(&target);
                    if is_valid_app_exe(&target_path) {
                        let key = target.to_ascii_lowercase();
                        by_exe.entry(key).or_insert((display_name, target_path));
                    }
                }
            }
        }
    }

    // 2. Scan Registry Uninstall keys (HKLM 64/32 + HKCU)
    let hives: &[(&str, winreg::HKEY)] = &[
        (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", HKEY_LOCAL_MACHINE),
        (r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall", HKEY_LOCAL_MACHINE),
        (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", HKEY_CURRENT_USER),
    ];

    for (subkey_path, hive) in hives {
        let root = RegKey::predef(*hive);
        let Ok(uninstall) = root.open_subkey_with_flags(subkey_path, KEY_READ) else {
            continue;
        };
        for name in uninstall.enum_keys().flatten() {
            let Ok(app_key) = uninstall.open_subkey_with_flags(&name, KEY_READ) else {
                continue;
            };
            let display_name: String = app_key.get_value("DisplayName").unwrap_or_default();
            let display_name = display_name.trim().to_string();
            if display_name.is_empty() || is_excluded_name(&display_name) {
                continue;
            }

            let display_icon: String = app_key.get_value("DisplayIcon").unwrap_or_default();
            let candidate = clean_registry_exe_path(&display_icon);
            if let Some(exe_path) = candidate {
                if is_valid_app_exe(&exe_path) {
                    let key = exe_path.to_string_lossy().to_ascii_lowercase();
                    by_exe.entry(key).or_insert((display_name, exe_path));
                }
            }
        }
    }

    // Deduplicate by process_name when pointing to same app, extract/cache PNG icons
    let mut apps: Vec<ScannedApp> = by_exe
        .into_values()
        .map(|(display_name, exe_path)| {
            let exe_str = exe_path.to_string_lossy().into_owned();
            let selected = build_selected_app(&display_name, &exe_str, AppSource::Scanner);
            let icon_data_url = get_or_extract_icon_data_url(&exe_path, &cache_dir)
                .map(|png_bytes| format!("data:image/png;base64,{}", STANDARD.encode(png_bytes)));

            ScannedApp {
                id: selected.id,
                display_name: selected.display_name,
                exe_path: selected.exe_path,
                process_name: selected.process_name,
                install_dir_regex: selected.install_dir_regex,
                match_mode: selected.match_mode,
                icon_data_url,
            }
        })
        .collect();

    apps.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });

    fn get_or_extract_icon_data_url(exe_path: &Path, cache_dir: &Path) -> Option<Vec<u8>> {
        let hash = fnv1a_64(&exe_path.to_string_lossy().to_ascii_lowercase());
        let cache_file = cache_dir.join(format!("{hash:016x}.png"));
        if let Ok(cached) = std::fs::read(&cache_file) {
            if !cached.is_empty() {
                return Some(cached);
            }
        }
        let png_bytes = extract_exe_icon_png(exe_path)?;
        let _ = std::fs::write(&cache_file, &png_bytes);
        Some(png_bytes)
    }

    apps
}

#[cfg(windows)]
fn is_excluded_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("uninstall")
        || l.contains("удалить")
        || l.contains("деинсталл")
        || l.contains("update")
        || l.contains("redistributable")
        || l.contains("sdk")
        || l.contains("runtime")
        || l.contains("driver")
        || l.contains("manual")
        || l.contains("readme")
        || l.contains("help")
        || l.contains("документац")
}

#[cfg(windows)]
fn is_valid_app_exe(path: &std::path::Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !ext_ok {
        return false;
    }
    let fname = path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if fname.starts_with("unins")
        || fname.contains("uninstall")
        || fname == "msiexec.exe"
        || fname == "update.exe"
        || fname == "squirrel.exe"
        || fname == "setup.exe"
        || fname == "cmd.exe"
        || fname == "powershell.exe"
        || fname == "explorer.exe"
        || fname == "rundll32.exe"
        || fname == "ibr-proxy.exe"
        || fname == "ibr-proxy-service.exe"
    {
        return false;
    }
    true
}

#[cfg(windows)]
fn clean_registry_exe_path(raw: &str) -> Option<std::path::PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip trailing `,0` or `,-101` icon index
    let without_idx = trimmed.split(',').next().unwrap_or(trimmed).trim();
    let unquoted = without_idx.trim_matches('"').trim();
    if unquoted.to_ascii_lowercase().ends_with(".exe") {
        Some(std::path::PathBuf::from(unquoted))
    } else {
        None
    }
}

/// Pure-Rust `[MS-SHLLINK]` binary parser extracting LocalBasePath (+ Unicode if present) from Windows `.lnk` files.
#[cfg(windows)]
fn parse_lnk_target(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 76 {
        return None;
    }
    // HeaderSize must be 0x0000004C (76)
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    if header_size != 0x4C {
        return None;
    }
    let flags = u32::from_le_bytes(bytes[20..24].try_into().ok()?);
    let has_id_list = (flags & 0x01) != 0;
    let has_link_info = (flags & 0x02) != 0;
    if !has_link_info {
        return None;
    }

    let mut offset = 76usize;
    if has_id_list {
        if offset + 2 > bytes.len() {
            return None;
        }
        let id_list_size = u16::from_le_bytes(bytes[offset..offset + 2].try_into().ok()?) as usize;
        offset = offset.checked_add(2 + id_list_size)?;
    }

    if offset + 28 > bytes.len() {
        return None;
    }
    let link_info_size = u32::from_le_bytes(bytes[offset..offset + 4].try_into().ok()?) as usize;
    let link_info_header_size =
        u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
    let link_info_flags = u32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().ok()?);
    if (link_info_flags & 0x01) == 0 || offset + link_info_size > bytes.len() {
        return None;
    }

    let info = &bytes[offset..offset + link_info_size];

    // Prefer Unicode offsets when LinkInfoHeaderSize >= 36
    if link_info_header_size >= 36 && info.len() >= 36 {
        let base_u_off = u32::from_le_bytes(info[28..32].try_into().ok()?) as usize;
        let suffix_u_off = u32::from_le_bytes(info[32..36].try_into().ok()?) as usize;
        if let Some(base) = read_utf16le_z(info, base_u_off) {
            let suffix = read_utf16le_z(info, suffix_u_off).unwrap_or_default();
            let full = format!("{base}{suffix}");
            if !full.is_empty() {
                return Some(full);
            }
        }
    }

    let base_off = u32::from_le_bytes(info[16..20].try_into().ok()?) as usize;
    let suffix_off = u32::from_le_bytes(info[24..28].try_into().ok()?) as usize;
    let base = read_ansi_z(info, base_off)?;
    let suffix = read_ansi_z(info, suffix_off).unwrap_or_default();
    Some(format!("{base}{suffix}"))
}

#[cfg(windows)]
fn read_utf16le_z(buf: &[u8], start: usize) -> Option<String> {
    if start >= buf.len() {
        return None;
    }
    let mut units = Vec::new();
    let mut pos = start;
    while pos + 1 < buf.len() {
        let u = u16::from_le_bytes([buf[pos], buf[pos + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        pos += 2;
    }
    String::from_utf16(&units).ok()
}

#[cfg(windows)]
fn read_ansi_z(buf: &[u8], start: usize) -> Option<String> {
    if start >= buf.len() {
        return None;
    }
    let end = buf[start..]
        .iter()
        .position(|&b| b == 0)
        .map(|i| start + i)
        .unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[start..end]).into_owned())
}

#[cfg(windows)]
pub fn extract_exe_icon_png(exe_path: &std::path::Path) -> Option<Vec<u8>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    let wide: Vec<u16> = OsStr::new(exe_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut shfi: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.is_null() {
            return None;
        }

        let mut icon_info: ICONINFO = std::mem::zeroed();
        let got_info = GetIconInfo(shfi.hIcon, &mut icon_info) != 0;
        DestroyIcon(shfi.hIcon);
        if !got_info {
            return None;
        }

        let hbm_color = icon_info.hbmColor;
        let hbm_mask = icon_info.hbmMask;
        let result = (|| -> Option<Vec<u8>> {
            if hbm_color.is_null() {
                return None;
            }
            let mut bm: BITMAP = std::mem::zeroed();
            if GetObjectW(
                hbm_color,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bm as *mut _ as *mut _,
            ) == 0
            {
                return None;
            }
            let width = bm.bmWidth.max(0) as u32;
            let height = bm.bmHeight.max(0) as u32;
            if width == 0 || height == 0 || width > 256 || height > 256 {
                return None;
            }

            let hdc = GetDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width as i32;
            bmi.bmiHeader.biHeight = -(height as i32); // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                hdc,
                hbm_color,
                0,
                height,
                pixels.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(std::ptr::null_mut(), hdc);
            if lines == 0 {
                return None;
            }

            // Convert BGRA -> RGBA and handle icons without an alpha channel
            let mut any_alpha = false;
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
                if px[3] != 0 {
                    any_alpha = true;
                }
            }
            if !any_alpha {
                for px in pixels.chunks_exact_mut(4) {
                    if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                        px[3] = 255;
                    }
                }
            }

            let mut out = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut out, width, height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().ok()?;
                writer.write_image_data(&pixels).ok()?;
            }
            Some(out)
        })();

        if !hbm_color.is_null() {
            DeleteObject(hbm_color);
        }
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        result
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn scans_real_windows_apps_and_extracts_icons() {
        let apps = scan_windows_apps();
        assert!(
            apps.len() >= 3,
            "expected at least 3 installed desktop apps on Windows, got {}",
            apps.len()
        );
        let with_icons = apps.iter().filter(|a| a.icon_data_url.is_some()).count();
        assert!(
            with_icons >= 1,
            "expected at least 1 app with extracted PNG icon"
        );
    }
}
