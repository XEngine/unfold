use crate::settings::{FORMATS, Settings};
use std::{
    ffi::{OsStr, c_void},
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE},
};

fn set(root: &RegKey, path: &str, name: &str, value: &str) -> io::Result<()> {
    root.create_subkey(path)?.0.set_value(name, &value)
}

fn delete_key(root: &RegKey, path: &str) -> io::Result<()> {
    match root.delete_subkey_all(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn delete_value(root: &RegKey, path: &str, name: &str) -> io::Result<()> {
    let key = match root.open_subkey_with_flags(path, KEY_READ | KEY_WRITE) {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    match key.delete_value(name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn apply(settings: &Settings) -> io::Result<()> {
    apply_at(
        &RegKey::predef(HKEY_CURRENT_USER),
        &std::env::current_exe()?,
        settings,
    )?;
    notify_shell();
    Ok(())
}

fn apply_at(root: &RegKey, exe: &Path, settings: &Settings) -> io::Result<()> {
    // Keep legacy ProgID/verb identifiers stable so existing Windows UserChoice
    // associations continue to work after the ZIP -> Unfold rename.
    let exe = exe.to_string_lossy();
    let command = format!("\"{exe}\" \"%1\"");
    let classes = "Software\\Classes";
    set(
        root,
        &format!("{classes}\\Zip.Extract"),
        "",
        "Extract archive with Unfold",
    )?;
    set(
        root,
        &format!("{classes}\\Zip.Extract\\DefaultIcon"),
        "",
        &format!("\"{exe}\",0"),
    )?;
    set(
        root,
        &format!("{classes}\\Zip.Extract\\shell\\open\\command"),
        "",
        &command,
    )?;
    set(
        root,
        &format!("{classes}\\Applications\\unfold.exe"),
        "FriendlyAppName",
        "Unfold",
    )?;
    set(
        root,
        &format!("{classes}\\Applications\\unfold.exe\\shell\\open\\command"),
        "",
        &command,
    )?;
    delete_key(root, "Software\\Unfold\\Capabilities")?;
    set(
        root,
        "Software\\Unfold\\Capabilities",
        "ApplicationName",
        "Unfold",
    )?;
    set(
        root,
        "Software\\Unfold\\Capabilities",
        "ApplicationDescription",
        "Extract archives into a folder beside the original using 7-Zip.",
    )?;
    set(
        root,
        "Software\\RegisteredApplications",
        "Unfold",
        "Software\\Unfold\\Capabilities",
    )?;
    for extension in FORMATS {
        let open_with = format!("{classes}\\{extension}\\OpenWithProgids");
        let supported = format!("{classes}\\Applications\\unfold.exe\\SupportedTypes");
        let menu = format!("{classes}\\SystemFileAssociations\\{extension}\\shell\\Zip.Extract");
        if settings.extensions.iter().any(|s| s == extension) {
            set(root, &open_with, "Zip.Extract", "")?;
            set(root, &supported, extension, "")?;
            set(
                root,
                "Software\\Unfold\\Capabilities\\FileAssociations",
                extension,
                "Zip.Extract",
            )?;
            if settings.context_menu {
                verb(root, &menu, "Extract with Unfold", &command, &exe)?;
            } else {
                delete_key(root, &menu)?;
            }
        } else {
            delete_value(root, &open_with, "Zip.Extract")?;
            delete_value(root, &supported, extension)?;
            delete_key(root, &menu)?;
        }
    }
    for kind in ["*", "Directory"] {
        for (format, flag) in [("ZIP", "--compress-zip"), ("7z", "--compress-7z")] {
            let menu = format!("{classes}\\{kind}\\shell\\Zip.Compress{format}");
            if settings.context_menu {
                verb(
                    root,
                    &menu,
                    &format!("Compress to {format} with Unfold"),
                    &format!("\"{exe}\" {flag} \"%1\""),
                    &exe,
                )?;
            } else {
                delete_key(root, &menu)?;
            }
        }
    }
    Ok(())
}

fn verb(root: &RegKey, path: &str, title: &str, command: &str, exe: &str) -> io::Result<()> {
    set(root, path, "", title)?;
    set(root, path, "Icon", &format!("\"{exe}\",0"))?;
    set(root, path, "MultiSelectModel", "Single")?;
    set(root, &format!("{path}\\command"), "", command)
}

pub fn uninstall() -> io::Result<()> {
    let script = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("scripts/modern-menu.ps1");
    if script.is_file() {
        modern_menu("Disable")?;
    }
    uninstall_at(&RegKey::predef(HKEY_CURRENT_USER))?;
    notify_shell();
    Ok(())
}

pub fn modern_menu(action: &str) -> io::Result<String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    let root = exe.parent().unwrap();
    let script = root.join("scripts/modern-menu.ps1");
    if !script.is_file() {
        return Err(io::Error::other(
            "Install the current Unfold build to enable its Windows 11 menu.",
        ));
    }
    let result = std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script)
        .arg("-Action")
        .arg(action)
        .arg("-InstallationDirectory")
        .arg(root)
        .creation_flags(0x08000000)
        .output()?;
    if result.status.success() {
        Ok(modern_menu_status())
    } else {
        Err(io::Error::other(modern_menu_status()))
    }
}

pub fn modern_menu_status() -> String {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Unfold\\ExplorerIntegration")
        .and_then(|key| key.get_value::<String, _>("Detail"))
        .unwrap_or_else(|_| "Windows 11 menu is not registered yet. Classic actions are available under Show more options.".into())
}

fn uninstall_at(root: &RegKey) -> io::Result<()> {
    let classes = "Software\\Classes";
    for extension in FORMATS {
        delete_value(
            root,
            &format!("{classes}\\{extension}\\OpenWithProgids"),
            "Zip.Extract",
        )?;
        delete_key(
            root,
            &format!("{classes}\\SystemFileAssociations\\{extension}\\shell\\Zip.Extract"),
        )?;
    }
    for kind in ["*", "Directory"] {
        for format in ["ZIP", "7z"] {
            delete_key(
                root,
                &format!("{classes}\\{kind}\\shell\\Zip.Compress{format}"),
            )?;
        }
    }
    delete_key(root, &format!("{classes}\\Zip.Extract"))?;
    delete_key(root, &format!("{classes}\\Applications\\unfold.exe"))?;
    delete_key(root, "Software\\Unfold\\Capabilities")?;
    delete_value(root, "Software\\RegisteredApplications", "Unfold")
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(event: i32, flags: u32, first: *const c_void, second: *const c_void);
    fn ShellExecuteW(
        hwnd: *mut c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
}

fn notify_shell() {
    unsafe {
        SHChangeNotify(0x08000000, 0, std::ptr::null(), std::ptr::null());
    }
}

pub fn open(target: &OsStr) -> io::Result<()> {
    let target = wide(&shell_path(target));
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result <= 32 {
        Err(io::Error::other(format!(
            "Windows could not open this location (code {result})."
        )))
    } else {
        Ok(())
    }
}

pub(crate) fn shell_path(path: &OsStr) -> std::ffi::OsString {
    let text = path.to_string_lossy();
    if let Some(tail) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{tail}").into()
    } else if let Some(tail) = text.strip_prefix(r"\\?\") {
        tail.into()
    } else {
        path.to_os_string()
    }
}

pub fn default_apps() -> io::Result<()> {
    open(OsStr::new(
        "ms-settings:defaultapps?registeredAppUser=Unfold",
    ))
}

pub fn default_summary() -> String {
    [".zip", ".7z", ".rar"]
        .iter()
        .map(|extension| {
            // AssocQueryString(extension) can resolve the machine-wide handler
            // instead of Explorer's per-user UserChoice. Read that override first.
            let user_choice = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\{extension}\\UserChoice"))
                .and_then(|key| key.get_value::<String, _>("ProgId"))
                .ok();
            let association = user_choice.as_deref().unwrap_or(extension);
            let known = match association {
                "CompressedFolder" => Some("Windows File Explorer".to_string()),
                "Zip.Extract" => Some("Unfold".to_string()),
                _ => None,
            };
            let name = known.or_else(|| association_string(association, 4))
                .or_else(|| {
                    user_choice.or_else(|| association_string(extension, 20)).map(|progid| {
                        if progid == "CompressedFolder" {
                            "Windows File Explorer".into()
                        } else if progid == "Zip.Extract" {
                            "Unfold".into()
                        } else {
                            progid
                        }
                    })
                })
                .unwrap_or_else(|| "Default not reported".into());
            format!("{extension}: {name}")
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn association_string(extension: &str, kind: u32) -> Option<String> {
    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn AssocQueryStringW(
            flags: u32,
            kind: u32,
            association: *const u16,
            extra: *const u16,
            output: *mut u16,
            length: *mut u32,
        ) -> i32;
    }
    let extension = wide(OsStr::new(extension));
    let mut length = 0;
    unsafe {
        AssocQueryStringW(
            0,
            kind,
            extension.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
        );
    }
    if length == 0 || length > 32768 {
        return None;
    }
    let mut buffer = vec![0; length as usize];
    let result = unsafe {
        AssocQueryStringW(
            0,
            kind,
            extension.as_ptr(),
            std::ptr::null(),
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    if result != 0 {
        return None;
    }
    let end = buffer
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(buffer.len());
    let value = String::from_utf16_lossy(&buffer[..end]);
    (!value.is_empty()).then_some(value)
}

// Keep Windows' normal delete confirmation. It also confirms permanent deletion
// when the source drive has no Recycle Bin instead of silently destroying it.
pub fn recycle(path: &Path) -> io::Result<()> {
    #[cfg_attr(target_arch = "x86", repr(C, packed(1)))]
    #[cfg_attr(not(target_arch = "x86"), repr(C))]
    struct FileOperation {
        window: *mut c_void,
        function: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        aborted: i32,
        mappings: *mut c_void,
        title: *const u16,
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHFileOperationW(operation: *mut FileOperation) -> i32;
    }
    let path = std::path::absolute(path)?;
    let mut from = wide(&shell_path(path.as_os_str()));
    from.push(0);
    let mut operation = FileOperation {
        window: std::ptr::null_mut(),
        function: 3,
        from: from.as_ptr(),
        to: std::ptr::null(),
        flags: 0x40 | 0x4000,
        aborted: 0,
        mappings: std::ptr::null_mut(),
        title: std::ptr::null(),
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result == 0 && operation.aborted == 0 {
        Ok(())
    } else {
        Err(io::Error::other(
            "Extraction succeeded, but the original archive was kept because recycling failed or was canceled.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_and_uninstall_preserve_other_apps() {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!("Software\\UnfoldTests\\Integration-{}", std::process::id());
        let (sandbox, _) = root.create_subkey(&path).unwrap();
        set(
            &sandbox,
            "Software\\Classes\\.zip\\OpenWithProgids",
            "Other.App",
            "",
        )
        .unwrap();
        let mut settings = Settings {
            extensions: vec![".zip".into()],
            ..Default::default()
        };
        apply_at(
            &sandbox,
            Path::new(r"C:\App with spaces\unfold.exe"),
            &settings,
        )
        .unwrap();
        let key = sandbox
            .open_subkey("Software\\Classes\\*\\shell\\Zip.CompressZIP\\command")
            .unwrap();
        assert_eq!(
            key.get_value::<String, _>("").unwrap(),
            r#""C:\App with spaces\unfold.exe" --compress-zip "%1""#
        );
        settings.context_menu = false;
        settings.extensions.clear();
        apply_at(
            &sandbox,
            Path::new(r"C:\App with spaces\unfold.exe"),
            &settings,
        )
        .unwrap();
        assert!(
            sandbox
                .open_subkey("Software\\Classes\\*\\shell\\Zip.CompressZIP")
                .is_err()
        );
        uninstall_at(&sandbox).unwrap();
        let key = sandbox
            .open_subkey("Software\\Classes\\.zip\\OpenWithProgids")
            .unwrap();
        assert_eq!(key.get_value::<String, _>("Other.App").unwrap(), "");
        assert!(key.get_value::<String, _>("Zip.Extract").is_err());
        root.delete_subkey_all(path).unwrap();
    }
}
