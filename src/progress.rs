use std::{
    ffi::OsString,
    io::{BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Progress {
    pub archive: String,
    pub destination: String,
    pub file: String,
    pub percent: u32,
    pub elapsed: Duration,
    pub status: String,
    pub done: bool,
    pub failed: bool,
    pub needs_password: bool,
    pub password: Option<String>,
    pub show_dialog: bool,
    pub explorer_ready: bool,
    pub explorer_destinations: std::collections::VecDeque<String>,
    progress_base: u32,
    progress_span: u32,
}
pub type Shared = Arc<Mutex<Progress>>;

pub fn shared(demo: bool) -> Shared {
    Arc::new(Mutex::new(Progress {
        archive: if demo {
            "Summer collection.7z"
        } else {
            "Opening archive…"
        }
        .into(),
        destination: if demo {
            r"C:\Downloads\Summer collection"
        } else {
            "Preparing destination…"
        }
        .into(),
        file: "Reading archive…".into(),
        percent: 0,
        elapsed: Duration::ZERO,
        status: "Preparing extraction".into(),
        done: false,
        failed: false,
        needs_password: false,
        password: None,
        show_dialog: true,
        explorer_ready: true,
        explorer_destinations: Default::default(),
        progress_base: 0,
        progress_span: 100,
    }))
}

pub fn demo(state: Shared, cancel: Arc<AtomicBool>) {
    let start = Instant::now();
    for percent in 0..=100 {
        if cancel.load(Ordering::Relaxed) {
            finish(&state, "Canceled — demo files were never written", false);
            return;
        }
        {
            let mut s = state.lock().unwrap();
            s.percent = percent;
            s.elapsed = start.elapsed();
            s.file = format!("photos / summer / IMG_{:04}.jpg", percent * 12 + 1);
            s.status = "Extracting · simulated progress".into();
        }
        thread::sleep(Duration::from_millis(120));
    }
    finish(&state, "Extraction complete · demo", false);
}

fn finish(state: &Shared, status: &str, failed: bool) {
    let mut s = state.lock().unwrap();
    s.status = status.into();
    s.done = true;
    s.failed = failed;
    s.needs_password = false;
}

pub fn run(
    archives: Vec<OsString>,
    state: Shared,
    cancel: Arc<AtomicBool>,
    settings: crate::settings::Settings,
) {
    run_with_recycler(
        archives,
        state,
        cancel,
        settings,
        crate::integration::recycle,
    );
}

fn run_with_recycler(
    archives: Vec<OsString>,
    state: Shared,
    cancel: Arc<AtomicBool>,
    settings: crate::settings::Settings,
    recycle: fn(&Path) -> std::io::Result<()>,
) {
    let engine = match crate::find_engine() {
        Ok(path) => path,
        Err(error) => {
            finish(&state, &error, true);
            return;
        }
    };
    for archive in archives {
        let original = std::fs::metadata(&archive).ok();
        if cancel.load(Ordering::Relaxed) {
            finish(&state, "Extraction canceled", false);
            return;
        }
        let mut password = String::new();
        loop {
            match extract(&engine, Path::new(&archive), &state, &cancel, &password) {
                Ok(()) => break,
                Err(error) if error.to_ascii_lowercase().contains("password") => {
                    {
                        let mut s = state.lock().unwrap();
                        s.status = "Password required or incorrect. Type the password below and press Enter.".into();
                        s.needs_password = true;
                    }
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Some(value) = state.lock().unwrap().password.take() {
                            password = value;
                            break;
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                }
                Err(error) => {
                    finish(&state, &error, true);
                    return;
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            finish(&state, "Extraction canceled · partial files kept", false);
            return;
        }
        if settings.open_folder && !settings.explorer_progress {
            let destination = state.lock().unwrap().destination.clone();
            if let Err(error) = crate::explorer::open_destination(Path::new(&destination)) {
                finish(
                    &state,
                    &format!("Extraction succeeded. Could not open the destination: {error}"),
                    true,
                );
                return;
            }
        }
        if settings.recycle_archive {
            let current = std::fs::metadata(&archive).ok();
            if !original
                .as_ref()
                .zip(current.as_ref())
                .is_some_and(|(a, b)| a.len() == b.len() && a.modified().ok() == b.modified().ok())
            {
                finish(
                    &state,
                    "Extraction succeeded. The archive changed during extraction and was kept.",
                    true,
                );
                return;
            }
            if is_split_archive(Path::new(&archive)) {
                finish(
                    &state,
                    "Extraction succeeded. Multi-volume archives are kept; automatic removal only supports single-file archives.",
                    true,
                );
                return;
            }
            if cancel.load(Ordering::Relaxed) {
                finish(&state, "Extraction canceled · original archive kept", false);
                return;
            }
            if let Err(error) = recycle(Path::new(&archive)) {
                finish(&state, &error.to_string(), true);
                return;
            }
        }
    }
    state.lock().unwrap().percent = 100;
    finish(&state, "Extraction complete", false);
}

fn is_split_archive(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    (extension.len() == 3 && extension.bytes().all(|c| c.is_ascii_digit()))
        || (name.ends_with(".rar")
            && name.rsplit_once(".part").is_some_and(|(_, part)| {
                part.strip_suffix(".rar")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            }))
        || (extension == "rar" && path.with_extension("r00").exists())
        || (extension == "zip" && path.with_extension("z01").exists())
}

pub fn compress(input: &Path, format: &str, state: Shared, cancel: Arc<AtomicBool>, level: u32) {
    let result = compress_inner(input, format, &state, &cancel, level);
    if cancel.load(Ordering::Relaxed) {
        finish(&state, "Compression canceled · source files kept", false);
    } else if let Err(error) = result {
        finish(&state, &error, true);
    } else {
        state.lock().unwrap().percent = 100;
        finish(&state, "Compression complete", false);
    }
}

fn compress_inner(
    input: &Path,
    format: &str,
    state: &Shared,
    cancel: &AtomicBool,
    level: u32,
) -> Result<(), String> {
    let engine = crate::find_engine()?;
    let input = std::fs::canonicalize(input).map_err(|e| e.to_string())?;
    let parent = input
        .parent()
        .ok_or("Choose a file or folder, not an entire drive.")?;
    let name = input
        .file_name()
        .ok_or("This location cannot be compressed.")?;
    let mut base = name.to_os_string();
    base.push(format!(".{format}"));
    let staging = crate::reserve_folder(
        parent,
        std::ffi::OsStr::new(&format!(".zip-working-{}", std::process::id())),
    )
    .map_err(|e| e.to_string())?;
    let archive = staging.join(format!("archive.{format}"));
    {
        let mut s = state.lock().unwrap();
        s.archive = name.to_string_lossy().into_owned();
        s.destination = parent.join(&base).display().to_string();
        s.file = "Reading files…".into();
        s.status = "Creating archive".into();
    }
    let mut command = Command::new(engine);
    command
        .current_dir(parent)
        .args(["a", "-bb1", "-bsp1", "-sccUTF-8"])
        .arg(format!("-t{format}"))
        .arg(format!("-mx={level}"))
        .arg("--")
        .arg(&archive)
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Err(error) = execute(command, state, cancel) {
        return Err(format!(
            "{error}\nPartial archive, if any: {}",
            archive.display()
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let destination = publish_archive(&archive, parent, &base).map_err(|e| {
        format!(
            "Could not save archive: {e}. Completed archive: {}",
            archive.display()
        )
    })?;
    state.lock().unwrap().destination = destination.display().to_string();
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_dir(&staging);
    Ok(())
}

fn publish_archive(
    source: &Path,
    parent: &Path,
    name: &std::ffi::OsStr,
) -> std::io::Result<std::path::PathBuf> {
    for index in 1..=10000 {
        let mut candidate = name.to_os_string();
        if index > 1 {
            let path = Path::new(name);
            candidate = path.file_stem().unwrap_or(name).to_os_string();
            candidate.push(format!(
                " ({index}).{}",
                path.extension().unwrap_or_default().to_string_lossy()
            ));
        }
        let path = parent.join(candidate);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut output) => {
                let result = (|| {
                    let mut input = std::fs::File::open(source)?;
                    std::io::copy(&mut input, &mut output)?;
                    output.sync_all()
                })();
                drop(output);
                if let Err(error) = result {
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other("Too many archives with this name"))
}

fn extract(
    engine: &Path,
    archive: &Path,
    state: &Shared,
    cancel: &AtomicBool,
    password: &str,
) -> Result<(), String> {
    let archive = std::fs::canonicalize(archive)
        .map_err(|e| format!("Cannot open {}: {e}", archive.display()))?;
    if !archive.is_file() {
        return Err("The selected archive is not a file.".into());
    }
    let destination =
        crate::reserve_folder(archive.parent().unwrap(), &crate::folder_name(&archive))
            .map_err(|e| format!("Cannot create destination: {e}"))?;
    {
        let mut s = state.lock().unwrap();
        s.archive = archive.file_name().unwrap().to_string_lossy().into_owned();
        s.destination = destination.display().to_string();
        s.explorer_destinations
            .push_back(destination.display().to_string());
        s.percent = 0;
        s.file = "Reading archive…".into();
        s.status = "Extracting archive".into();
        s.elapsed = Duration::ZERO;
    }
    let chained = is_compressed_tar(&archive);
    let staging = if chained {
        Some(
            crate::reserve_folder(
                archive.parent().unwrap(),
                std::ffi::OsStr::new(&format!(".unfold-intermediate-{}", std::process::id())),
            )
            .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    {
        let mut s = state.lock().unwrap();
        s.progress_base = 0;
        s.progress_span = if chained { 50 } else { 100 };
        if chained {
            s.status = "Step 1 of 2 · decompressing TAR archive".into();
        }
    }
    let result = (|| {
        extract_into(
            engine,
            &archive,
            staging.as_deref().unwrap_or(&destination),
            state,
            cancel,
            password,
            false,
        )?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if let Some(staging) = staging.as_ref() {
            let entries = std::fs::read_dir(staging)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            if entries.len() != 1 || !entries[0].file_type().map_err(|e| e.to_string())?.is_file() {
                return Err(format!(
                    "Expected one intermediate TAR file. Decompressed contents were kept in {}",
                    staging.display()
                ));
            }
            let tar = entries[0].path();
            {
                let mut s = state.lock().unwrap();
                s.percent = 50;
                s.progress_base = 50;
                s.progress_span = 50;
                s.status = "Step 2 of 2 · unpacking TAR contents".into();
            }
            extract_into(engine, &tar, &destination, state, cancel, password, true)?;
            if !cancel.load(Ordering::Relaxed) {
                std::fs::remove_file(&tar).map_err(|e| {
                    format!("Contents extracted, but could not remove the intermediate TAR: {e}")
                })?;
                std::fs::remove_dir(staging).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    if result.is_err() || cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_dir(&destination);
        if let Some(staging) = staging.as_ref() {
            let _ = std::fs::remove_dir(staging);
        }
    }
    result.map_err(|error| {
        format!(
            "{error}\nOriginal archive kept. Partial files, if any, are in {}{}",
            destination.display(),
            staging
                .as_ref()
                .map(|p| format!(" or {}", p.display()))
                .unwrap_or_default()
        )
    })
}

fn is_compressed_tar(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    [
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
        ".tgz",
        ".tbz",
        ".tbz2",
        ".txz",
        ".tzst",
        ".taz",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
}

fn extract_into(
    engine: &Path,
    archive: &Path,
    destination: &Path,
    state: &Shared,
    cancel: &AtomicBool,
    password: &str,
    force_tar: bool,
) -> Result<(), String> {
    let mut output = OsString::from("-o");
    output.push(destination);
    let mut command = Command::new(engine);
    command
        .args(["x", "-aou", "-bb1", "-bsp1", "-sccUTF-8"])
        .arg(format!("-p{password}"))
        .arg(output);
    if force_tar {
        command.arg("-ttar");
    }
    command
        .arg("--")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    execute(command, state, cancel)
}

fn execute(mut command: Command, state: &Shared, cancel: &AtomicBool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Cannot start 7-Zip: {error}"))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let reader_state = state.clone();
    let reader = thread::spawn(move || {
        let mut record = Vec::new();
        for byte in BufReader::new(stdout).bytes() {
            let Ok(byte) = byte else {
                break;
            };
            if matches!(byte, b'\r' | b'\n' | 8) {
                if !record.is_empty() {
                    parse_record(&String::from_utf8_lossy(&record), &reader_state);
                    record.clear();
                }
            } else if record.len() < 8192 {
                record.push(byte);
            }
        }
        parse_record(&String::from_utf8_lossy(&record), &reader_state);
    });
    let errors = thread::spawn(move || {
        let mut tail = Vec::new();
        for byte in BufReader::new(stderr).bytes().flatten() {
            if tail.len() == 8192 {
                tail.drain(..4096);
            }
            tail.push(byte);
        }
        String::from_utf8_lossy(&tail).into_owned()
    });
    let started = Instant::now();
    let result = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            break child.wait();
        }
        state.lock().unwrap().elapsed = started.elapsed();
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    let _ = reader.join();
    let error = errors.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    match result {
        Ok(status) if status.success() => Ok(()),
        result => {
            let detail = match result {
                Ok(status) => format!("7-Zip exited with code {}", status.code().unwrap_or(-1)),
                Err(e) => e.to_string(),
            };
            Err(format!("{detail}. {error}"))
        }
    }
}

fn parse_record(record: &str, state: &Shared) {
    let text = record.trim();
    let mut s = state.lock().unwrap();
    if let Some((prefix, rest)) = text.split_once('%') {
        if let Ok(percent) = prefix.trim().parse::<u32>() {
            s.percent = s.progress_base + percent.min(100) * s.progress_span / 100;
            if let Some((_, file)) = rest.split_once(" - ") {
                s.file = file.into();
            }
        }
    } else if let Some(file) = text.strip_prefix("- ").or_else(|| text.strip_prefix("+ ")) {
        s.file = file.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_tar_extracts_contents_and_preserves_originals() {
        let Ok(engine) = crate::find_engine() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("unfold-tar-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("hello.txt"), "TAR fixture").unwrap();
        let tar = root.join("original.tar");
        assert!(
            Command::new(&engine)
                .current_dir(&root)
                .args(["a", "-ttar"])
                .arg(&tar)
                .arg("hello.txt")
                .output()
                .unwrap()
                .status
                .success()
        );
        for (codec, suffix) in [
            ("gzip", "tar.gz"),
            ("gzip", "tgz"),
            ("bzip2", "tar.bz2"),
            ("bzip2", "tbz2"),
            ("xz", "tar.xz"),
            ("xz", "txz"),
        ] {
            let archive = root.join(format!("sample.{suffix}"));
            assert!(
                Command::new(&engine)
                    .args(["a", &format!("-t{codec}")])
                    .arg(&archive)
                    .arg(&tar)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            let state = shared(false);
            extract(&engine, &archive, &state, &AtomicBool::new(false), "").unwrap();
            let destination = std::path::PathBuf::from(&state.lock().unwrap().destination);
            assert_eq!(
                std::fs::read_to_string(destination.join("hello.txt")).unwrap(),
                "TAR fixture"
            );
            assert!(!destination.join("original.tar").exists());
            assert!(archive.is_file());
        }
        let invalid = root.join("invalid.tar.gz");
        assert!(
            Command::new(&engine)
                .args(["a", "-tgzip"])
                .arg(&invalid)
                .arg(root.join("hello.txt"))
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(
            extract(
                &engine,
                &invalid,
                &shared(false),
                &AtomicBool::new(false),
                ""
            )
            .is_err()
        );
        assert!(invalid.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn recycle_only_runs_after_success_and_when_enabled() {
        use std::sync::atomic::AtomicUsize;
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn recycle_stub(_: &Path) -> std::io::Result<()> {
            CALLS.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        let Ok(engine) = crate::find_engine() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("zip-recycle-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("source.txt");
        let archive = root.join("source.zip");
        std::fs::write(&input, "keep me").unwrap();
        assert!(
            Command::new(engine)
                .arg("a")
                .arg(&archive)
                .arg(&input)
                .output()
                .unwrap()
                .status
                .success()
        );
        let settings = crate::settings::Settings {
            recycle_archive: true,
            ..Default::default()
        };
        for (enabled, canceled, valid, expected) in [
            (false, false, true, 0),
            (true, true, true, 0),
            (true, false, false, 0),
            (true, false, true, 1),
        ] {
            CALLS.store(0, Ordering::Relaxed);
            let mut options = settings.clone();
            options.recycle_archive = enabled;
            let state = shared(false);
            run_with_recycler(
                vec![if valid {
                    archive.clone().into_os_string()
                } else {
                    root.join("missing.zip").into_os_string()
                }],
                state,
                Arc::new(AtomicBool::new(canceled)),
                options,
                recycle_stub,
            );
            assert_eq!(CALLS.load(Ordering::Relaxed), expected);
            assert!(archive.is_file());
        }
        for name in ["data.7z.001", "data.part01.rar", "data.part2.rar"] {
            assert!(is_split_archive(Path::new(name)));
        }
        assert!(!is_split_archive(Path::new("normal.zip")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compression_keeps_sources_and_existing_archives() {
        let Ok(engine) = crate::find_engine() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("zip-compress-test-{}", std::process::id()));
        let input = root.join("folder 日本語");
        std::fs::create_dir_all(&input).unwrap();
        std::fs::write(input.join("hello.txt"), "Compression fixture").unwrap();
        let existing = root.join("folder 日本語.zip");
        std::fs::write(&existing, "do not overwrite").unwrap();
        for format in ["zip", "7z"] {
            let state = shared(false);
            compress_inner(&input, format, &state, &AtomicBool::new(false), 1).unwrap();
            let output = state.lock().unwrap().destination.clone();
            assert!(
                Command::new(&engine)
                    .arg("t")
                    .arg(&output)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            assert!(input.join("hello.txt").is_file());
            assert_eq!(
                std::fs::read_to_string(&existing).unwrap(),
                "do not overwrite"
            );
        }
        assert!(root.join("folder 日本語 (2).zip").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn demo_cancellation_finishes_without_extraction() {
        let state = shared(true);
        let cancel = Arc::new(AtomicBool::new(true));
        demo(state.clone(), cancel);
        let s = state.lock().unwrap();
        assert!(s.done);
        assert!(!s.failed);
        assert!(s.status.contains("Canceled"));
        assert_eq!(s.percent, 0);
    }
    #[test]
    fn console_progress_and_unicode_files() {
        let state = shared(false);
        parse_record(" 42% 12 - photos/日本語.jpg", &state);
        assert_eq!(state.lock().unwrap().percent, 42);
        assert_eq!(state.lock().unwrap().file, "photos/日本語.jpg");
        parse_record("- nested/another.txt", &state);
        parse_record("Everything is Ok", &state);
        assert_eq!(state.lock().unwrap().file, "nested/another.txt");
    }

    #[test]
    fn real_engine_extracts_and_reports_password_errors() {
        let Ok(engine) = crate::find_engine() else {
            return;
        };
        let root = std::env::temp_dir().join(format!("zip-engine-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let input = root.join("hello 日本語.txt");
        std::fs::write(&input, "Real extraction fixture").unwrap();
        for encrypted in [false, true] {
            let archive = root.join(if encrypted {
                "encrypted.7z"
            } else {
                "plain.zip"
            });
            let mut command = Command::new(&engine);
            command.arg("a").arg(&archive).arg(&input);
            if encrypted {
                command.args(["-pfixture-password", "-mhe=on"]);
            }
            assert!(command.output().unwrap().status.success());
            let state = shared(false);
            let cancel = AtomicBool::new(false);
            if encrypted {
                let error = extract(&engine, &archive, &state, &cancel, "").unwrap_err();
                assert!(error.to_ascii_lowercase().contains("password"), "{error}");
            }
            extract(
                &engine,
                &archive,
                &state,
                &cancel,
                if encrypted { "fixture-password" } else { "" },
            )
            .unwrap();
            let destination = state.lock().unwrap().destination.clone();
            assert_eq!(
                std::fs::read_to_string(Path::new(&destination).join(input.file_name().unwrap()))
                    .unwrap(),
                "Real extraction fixture"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
