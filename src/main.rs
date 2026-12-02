#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

mod explorer;
mod integration;
mod password;
mod progress;
mod settings;
mod settings_ui;
mod ui;
mod updates;

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args
        .first()
        .is_some_and(|argument| argument == "--update-worker")
    {
        if args.len() != 3 || (args[2] != "auto" && args[2] != "manual") {
            std::process::exit(1);
        }
        if let Err(error) = updates::worker(Path::new(&args[1]), args[2] == "manual") {
            updates::record_status(&format!("Update failed: {error}"));
            std::process::exit(1);
        }
        return;
    }
    if args.len() == 1 && args[0] == "--test-explorer-progress" {
        if let Err(error) = explorer::prototype::run() {
            message("Unfold prototype", &error.to_string(), true);
            std::process::exit(1);
        }
        return;
    }
    if args.is_empty() || (args.len() == 1 && args[0] == "--settings") {
        let _activity = application_lease();
        settings_ui::run();
        return;
    }
    if args.len() == 1 && args[0] == "--unregister" {
        if let Err(error) = integration::uninstall() {
            message(
                "Unfold",
                &format!("Windows integration failed: {error}"),
                true,
            );
            std::process::exit(1);
        }
        return;
    }
    let settings = match settings::Settings::load() {
        Ok(settings) => settings,
        Err(error) => {
            message("Unfold", &format!("Cannot read settings: {error}"), true);
            std::process::exit(1);
        }
    };
    if args.len() == 1 && args[0] == "--register" {
        if let Err(error) = settings.save() {
            message("Unfold", &format!("Cannot save settings: {error}"), true);
            std::process::exit(1);
        }
        let result = integration::apply(&settings);
        if let Err(error) = result {
            message(
                "Unfold",
                &format!("Windows integration failed: {error}"),
                true,
            );
            std::process::exit(1);
        }
        if settings.context_menu {
            // Failure to activate an unsigned identity must not break a working
            // installation. Settings exposes the reason and a retry button.
            let _ = integration::modern_menu("Enable");
        }
        return;
    }
    let demo = args.len() == 1 && args[0] == "--test-dialog";
    let compress = args.first().and_then(|flag| {
        if flag == "--compress-zip" {
            Some("zip")
        } else if flag == "--compress-7z" {
            Some("7z")
        } else {
            None
        }
    });
    if compress.is_some() && args.len() != 2 {
        message("Unfold", "Choose one file or folder to compress.", true);
        std::process::exit(1);
    }
    let _activity = application_lease();
    let state = progress::shared(demo);
    let explorer_mode = !demo && compress.is_none() && settings.explorer_progress;
    state.lock().unwrap().show_dialog = !explorer_mode;
    state.lock().unwrap().explorer_ready = !explorer_mode;
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let explorer_worker = explorer_mode.then(|| {
        let state = state.clone();
        let cancel = cancel.clone();
        std::thread::spawn(move || explorer::watch(state, cancel))
    });
    let worker_state = state.clone();
    let worker_cancel = cancel.clone();
    let worker_settings = settings.clone();
    let worker = std::thread::spawn(move || {
        if demo {
            progress::demo(worker_state, worker_cancel);
        } else if let Some(format) = compress {
            progress::compress(
                Path::new(&args[1]),
                format,
                worker_state,
                worker_cancel,
                worker_settings.compression_level,
            );
        } else {
            progress::run(args, worker_state, worker_cancel, worker_settings);
        }
    });
    ui::run(
        state.clone(),
        cancel.clone(),
        demo,
        settings.auto_close,
        compress.is_some(),
        explorer_mode,
    );
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = worker.join();
    if let Some(worker) = explorer_worker {
        let _ = worker.join();
    }
    if state.lock().unwrap().failed {
        std::process::exit(1);
    }
}

fn application_lease() -> Option<std::fs::File> {
    match updates::begin_application() {
        Ok(lease) => lease,
        Err(error) => {
            message(
                "Unfold",
                &format!("Could not coordinate with the updater: {error}"),
                true,
            );
            std::process::exit(1);
        }
    }
}

fn find_engine() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("UNFOLD_7ZIP").or_else(|| env::var_os("ZIP_7ZIP")) {
        let path = PathBuf::from(path);
        return path
            .is_file()
            .then_some(path)
            .ok_or("UNFOLD_7ZIP must point to 7z.exe.".into());
    }
    let bundled = env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .unwrap()
        .join("engine/7z.exe");
    if bundled.is_file() {
        return Ok(bundled);
    }
    for key in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = env::var_os(key) {
            let path = PathBuf::from(root).join("7-Zip/7z.exe");
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    Err("Install 7-Zip from https://www.7-zip.org, then try again.\n\nFor a custom installation, set ZIP_7ZIP to the full path of 7z.exe.".into())
}

fn folder_name(archive: &Path) -> OsString {
    let name = archive.file_name().unwrap_or_default();
    if let Some(text) = name.to_str() {
        let lower = text.to_ascii_lowercase();
        for suffix in [
            ".tar.gz",
            ".tar.gzip",
            ".tar.bz2",
            ".tar.bzip2",
            ".tar.xz",
            ".tar.zst",
            ".tar.zstd",
            ".tar.lzma",
            ".tar.lz",
            ".tar.z",
            ".7z.001",
            ".zip.001",
        ] {
            if lower.ends_with(suffix) && text.len() > suffix.len() {
                return OsString::from(&text[..text.len() - suffix.len()]);
            }
        }
    }
    let stem = archive.file_stem().unwrap_or(name);
    if stem.is_empty() || stem == "." || stem == ".." {
        "Extracted".into()
    } else {
        stem.to_os_string()
    }
}

fn reserve_folder(parent: &Path, name: &std::ffi::OsStr) -> io::Result<PathBuf> {
    for index in 1..=10000 {
        let mut candidate = name.to_os_string();
        if index > 1 {
            candidate.push(format!(" ({index})"));
        }
        let path = parent.join(candidate);
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Too many folders with this name",
    ))
}

#[cfg(windows)]
fn message(title: &str, text: &str, error: bool) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            flags: u32,
        ) -> i32;
    }
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            if error { 0x10 } else { 0x40 },
        );
    }
}

#[cfg(not(windows))]
fn message(title: &str, text: &str, _: bool) {
    eprintln!("{title}: {text}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_names() {
        for (input, expected) in [
            ("photos.zip", "photos"),
            ("backup.TAR.GZ", "backup"),
            ("a.b.7z", "a.b"),
            ("photos.7z.001", "photos"),
            ("日本語.zip", "日本語"),
        ] {
            assert_eq!(folder_name(Path::new(input)), OsString::from(expected));
        }
    }
    #[test]
    fn collisions_preserve_existing_files() {
        let root = env::temp_dir().join(format!("zip-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("photos"), "keep").unwrap();
        let folder = reserve_folder(&root, std::ffi::OsStr::new("photos")).unwrap();
        assert_eq!(folder, root.join("photos (2)"));
        assert_eq!(fs::read_to_string(root.join("photos")).unwrap(), "keep");
        fs::remove_dir_all(root).unwrap();
    }
}
