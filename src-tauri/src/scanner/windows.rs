#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct MsixAppEntry {
    pub display_name: String,
    pub real_exe_path: std::path::PathBuf,
    pub launch_alias_path: Option<std::path::PathBuf>,
}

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

    // 3. Scan MSIX / Microsoft Store packages (HKCU AppModel Repository)
    for msix in scan_msix_apps() {
        let key = msix.real_exe_path.to_string_lossy().to_ascii_lowercase();
        by_exe
            .entry(key)
            .or_insert((msix.display_name, msix.real_exe_path));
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
pub fn scan_msix_apps() -> Vec<MsixAppEntry> {
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    let root = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(packages) = root.open_subkey_with_flags(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
        KEY_READ,
    ) else {
        return Vec::new();
    };

    let alias_dir = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .map(|p| p.join("Microsoft").join("WindowsApps"));

    let mut pkg_names: Vec<String> = packages.enum_keys().flatten().collect();
    // Visit newer versions first so deduplication prefers the latest installed build
    pkg_names.sort_by(|a, b| b.cmp(a));

    let mut entries = Vec::new();
    let mut seen_exes: HashSet<String> = HashSet::new();

    for pkg_name in pkg_names {
        let pkg_lower = pkg_name.to_ascii_lowercase();
        if pkg_lower.starts_with("microsoft.")
            || pkg_lower.starts_with("microsoftwindows.")
            || pkg_lower.starts_with("windows.")
            || pkg_lower.contains("primaryruntime")
            || pkg_lower.contains("vclibs")
            || pkg_lower.contains("net.native")
        {
            continue;
        }

        let Ok(pkg_key) = packages.open_subkey_with_flags(&pkg_name, KEY_READ) else {
            continue;
        };
        let root_folder: String = pkg_key.get_value("PackageRootFolder").unwrap_or_default();
        if root_folder.trim().is_empty() {
            continue;
        }
        let root_path = Path::new(root_folder.trim());
        if !root_path.is_dir() {
            continue;
        }

        let reg_display_name: String = pkg_key.get_value("DisplayName").unwrap_or_default();
        let Ok(manifest_xml) = std::fs::read_to_string(root_path.join("AppxManifest.xml")) else {
            continue;
        };

        for entry in parse_appx_manifest_apps(
            &manifest_xml,
            root_path,
            &reg_display_name,
            alias_dir.as_deref(),
        ) {
            let key = entry.real_exe_path.to_string_lossy().to_ascii_lowercase();
            if seen_exes.insert(key) {
                entries.push(entry);
            }
        }
    }

    entries
}

#[cfg(windows)]
fn is_usable_display_name(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && !t.to_ascii_lowercase().starts_with("ms-resource:")
        && !t.starts_with("@{")
}

#[cfg(windows)]
fn unescape_xml_entities(raw: &str) -> String {
    raw.trim()
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(windows)]
fn normalize_rel_exe(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_start_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(windows)]
fn extract_xml_attr<'a>(tag: &'a str, attr_name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let needle = format!("{attr_name}=\"");
    let mut search_from = 0usize;
    while let Some(rel_pos) = tag[search_from..].find(&needle) {
        let pos = search_from + rel_pos;
        let boundary_ok = pos == 0 || matches!(bytes[pos - 1], b' ' | b'\t' | b'\r' | b'\n' | b':');
        let val_start = pos + needle.len();
        if boundary_ok {
            if let Some(val_end_rel) = tag[val_start..].find('"') {
                return Some(&tag[val_start..val_start + val_end_rel]);
            }
        }
        search_from = val_start;
    }
    None
}

#[cfg(windows)]
fn extract_xml_tag_text<'a>(xml: &'a str, tag_name: &str) -> Option<&'a str> {
    let open = format!("<{tag_name}>");
    let close = format!("</{tag_name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim())
}

#[cfg(windows)]
fn find_opening_tag_by_local_name<'a>(xml: &'a str, local_name: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = xml.as_bytes();
    let mut search_from = from;
    while let Some(rel) = xml[search_from..].find(local_name) {
        let name_start = search_from + rel;
        let name_end = name_start + local_name.len();
        let next_ok = name_end < bytes.len()
            && matches!(bytes[name_end], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/');
        let prev_ok = name_start > from && matches!(bytes[name_start - 1], b'<' | b':');
        if next_ok && prev_ok {
            let mut tag_start = name_start;
            while tag_start > from && bytes[tag_start - 1] != b'<' {
                let ch = bytes[tag_start - 1];
                if ch.is_ascii_alphanumeric() || ch == b':' || ch == b'_' || ch == b'-' {
                    tag_start -= 1;
                } else {
                    break;
                }
            }
            if tag_start > 0 && bytes[tag_start - 1] == b'<' {
                let open_pos = tag_start - 1;
                if let Some(gt_rel) = xml[name_end..].find('>') {
                    return Some((open_pos, name_end + gt_rel + 1));
                }
            }
        }
        search_from = name_end;
    }
    None
}

#[cfg(windows)]
fn extract_matching_execution_alias(
    app_inner: &str,
    app_exe_rel: &str,
    alias_dir: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let alias_root = alias_dir?;
    let app_exe_norm = normalize_rel_exe(app_exe_rel);
    let mut cursor = 0usize;

    while let Some((ext_open_start, ext_open_end)) =
        find_opening_tag_by_local_name(app_inner, "Extension", cursor)
    {
        let ext_open_tag = &app_inner[ext_open_start..ext_open_end];
        cursor = ext_open_end;

        let is_alias_ext = extract_xml_attr(ext_open_tag, "Category")
            .map(|c| c.eq_ignore_ascii_case("windows.appExecutionAlias"))
            .unwrap_or(false);
        if !is_alias_ext {
            continue;
        }

        if let Some(ext_exe) = extract_xml_attr(ext_open_tag, "Executable") {
            if normalize_rel_exe(ext_exe) != app_exe_norm {
                continue;
            }
        }

        // Scope search to this Extension element's closing tag
        let ext_body = match app_inner[ext_open_end..].find("Extension>") {
            Some(rel_end) => &app_inner[ext_open_end..ext_open_end + rel_end],
            None => &app_inner[ext_open_end..],
        };

        let mut alias_cursor = 0usize;
        while let Some((al_start, al_end)) =
            find_opening_tag_by_local_name(ext_body, "ExecutionAlias", alias_cursor)
        {
            let alias_tag = &ext_body[al_start..al_end];
            alias_cursor = al_end;
            if let Some(alias_name) = extract_xml_attr(alias_tag, "Alias") {
                let trimmed = alias_name.trim();
                if !trimmed.is_empty() {
                    let candidate = alias_root.join(trimmed);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    None
}

#[cfg(windows)]
fn parse_appx_manifest_apps(
    manifest_xml: &str,
    root_folder: &std::path::Path,
    reg_display_name: &str,
    alias_dir: Option<&std::path::Path>,
) -> Vec<MsixAppEntry> {
    if manifest_xml.contains("<Framework>true</Framework>") {
        return Vec::new();
    }

    let pkg_display = manifest_xml
        .find("<Properties>")
        .and_then(|start| {
            let end = manifest_xml[start..].find("</Properties>")?;
            extract_xml_tag_text(&manifest_xml[start..start + end], "DisplayName")
        })
        .unwrap_or("");

    let mut out = Vec::new();
    let mut cursor = 0usize;

    while let Some((open_start, open_end)) =
        find_opening_tag_by_local_name(manifest_xml, "Application", cursor)
    {
        let open_tag = &manifest_xml[open_start..open_end];
        let self_closing = open_tag.trim_end().ends_with("/>");
        let (inner, next_cursor) = if self_closing {
            ("", open_end)
        } else if let Some(close_rel) = manifest_xml[open_end..].find("</Application>") {
            (
                &manifest_xml[open_end..open_end + close_rel],
                open_end + close_rel + "</Application>".len(),
            )
        } else {
            break;
        };
        cursor = next_cursor;

        // Skip secondary launch entries with fixed parameters (e.g. uap10:Parameters="--open-skydive")
        if extract_xml_attr(open_tag, "Parameters").is_some() {
            continue;
        }

        let Some(app_exe_rel) = extract_xml_attr(open_tag, "Executable") else {
            continue;
        };

        let mut vis_display: Option<&str> = None;
        if let Some((v_start, v_end)) = find_opening_tag_by_local_name(inner, "VisualElements", 0) {
            let vis_tag = &inner[v_start..v_end];
            if extract_xml_attr(vis_tag, "AppListEntry")
                .map(|v| v.eq_ignore_ascii_case("none"))
                .unwrap_or(false)
            {
                continue;
            }
            vis_display = extract_xml_attr(vis_tag, "DisplayName");
        }

        let real_exe_path = root_folder.join(app_exe_rel.trim().replace('/', "\\"));
        if !is_valid_app_exe(&real_exe_path) {
            continue;
        }

        let raw_name = vis_display
            .filter(|s| is_usable_display_name(s))
            .or_else(|| is_usable_display_name(pkg_display).then_some(pkg_display))
            .or_else(|| is_usable_display_name(reg_display_name).then_some(reg_display_name))
            .or_else(|| real_exe_path.file_stem().and_then(|s| s.to_str()))
            .unwrap_or("");
        let display_name = unescape_xml_entities(raw_name);
        if display_name.is_empty() || is_excluded_name(&display_name) {
            continue;
        }

        let launch_alias_path =
            extract_matching_execution_alias(inner, app_exe_rel, alias_dir);

        out.push(MsixAppEntry {
            display_name,
            real_exe_path,
            launch_alias_path,
        });
    }

    out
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

    #[test]
    fn parses_openai_msix_manifest_and_skips_auxiliary_entries() {
        let tmp = std::env::temp_dir().join(format!(
            "ibr-msix-test-{}",
            uuid::Uuid::new_v4()
        ));
        let app_dir = tmp.join("app");
        let skydive_dir = app_dir.join("resources").join("skydive");
        let alias_dir = tmp.join("aliases");
        std::fs::create_dir_all(&skydive_dir).unwrap();
        std::fs::create_dir_all(&alias_dir).unwrap();

        std::fs::write(app_dir.join("ChatGPT.exe"), b"MZ").unwrap();
        std::fs::write(skydive_dir.join("Skydive.exe"), b"MZ").unwrap();
        std::fs::write(app_dir.join("resources").join("codex-command-runner.exe"), b"MZ").unwrap();
        std::fs::write(alias_dir.join("chatgpt-desktop.exe"), b"").unwrap();
        std::fs::write(alias_dir.join("openai-skydive-taskbar.exe"), b"").unwrap();

        let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<Package>
  <Properties>
    <DisplayName>ChatGPT</DisplayName>
  </Properties>
  <Applications>
    <Application Id="App" Executable="app/ChatGPT.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="ChatGPT" Description="ChatGPT" />
      <Extensions>
        <uap3:Extension Category="windows.appExecutionAlias">
          <uap3:AppExecutionAlias>
            <desktop:ExecutionAlias Alias="chatgpt-desktop.exe" />
          </uap3:AppExecutionAlias>
        </uap3:Extension>
      </Extensions>
    </Application>
    <Application Id="Skydive" Executable="app/ChatGPT.exe" EntryPoint="Windows.FullTrustApplication" uap10:Parameters="--open-skydive">
      <uap:VisualElements DisplayName="Skydive" />
      <Extensions>
        <uap5:Extension Category="windows.appExecutionAlias" Executable="app/resources/skydive/Skydive.exe">
          <uap5:AppExecutionAlias>
            <uap5:ExecutionAlias Alias="openai-skydive-taskbar.exe" />
          </uap5:AppExecutionAlias>
        </uap5:Extension>
      </Extensions>
    </Application>
    <Application Id="CodexCoreCommandRunner" Executable="app/resources/codex-command-runner.exe">
      <uap:VisualElements DisplayName="ChatGPT Core command runner" AppListEntry="none" />
    </Application>
  </Applications>
</Package>"#;

        let parsed = parse_appx_manifest_apps(manifest, &tmp, "ChatGPT", Some(&alias_dir));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].display_name, "ChatGPT");
        assert!(parsed[0]
            .real_exe_path
            .to_string_lossy()
            .ends_with(r"app\ChatGPT.exe"));
        assert!(parsed[0]
            .launch_alias_path
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .ends_with("chatgpt-desktop.exe"));

        let framework_manifest = "<Package><Properties><Framework>true</Framework></Properties></Package>";
        assert!(parse_appx_manifest_apps(framework_manifest, &tmp, "", Some(&alias_dir)).is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
