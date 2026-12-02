//! Stable GitHub Releases are the update channel. The copied worker runs outside
//! the installation and waits for all installed Unfold operations to finish.
use fs2::FileExt;
use reqwest::{blocking::Client, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const REGISTRY: &str = "Software\\Unfold\\Updater";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{9A03262C-D951-466A-9980-08A18BDA645A}_is1";
const MAX_INSTALLER: u64 = 200 * 1024 * 1024;
const DAY: u64 = 24 * 60 * 60;

pub fn repository() -> &'static str {
    option_env!("UNFOLD_UPDATE_REPOSITORY").unwrap_or("XEngine/unfold")
}

pub fn releases_url() -> String {
    format!("https://github.com/{}/releases", repository())
}

#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    url: String,
    size: u64,
    sha256: [u8; 32],
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn error(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn select_release(release: Release, current: &Version, repo: &str) -> io::Result<Option<Update>> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = Version::parse(
        release
            .tag_name
            .strip_prefix('v')
            .unwrap_or(&release.tag_name),
    )
    .map_err(|_| error("The release tag is not a valid version."))?;
    if !version.pre.is_empty() || !version.build.is_empty() || version <= *current {
        return Ok(None);
    }
    let name = format!("Unfold-Setup-{version}-x64.exe");
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| error("The latest release's Windows installer is not ready yet."))?;
    if asset.browser_download_url
        != format!(
            "https://github.com/{repo}/releases/download/{}/{name}",
            release.tag_name
        )
    {
        return Err(error("The update points outside this project's release."));
    }
    if asset.size == 0 || asset.size > MAX_INSTALLER {
        return Err(error("The release installer has an unexpected size."));
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| error("The release installer has no valid GitHub SHA-256 digest."))?;
    let mut sha256 = [0; 32];
    for (index, byte) in sha256.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16).map_err(io::Error::other)?;
    }
    Ok(Some(Update {
        version,
        url: asset.browser_download_url,
        size: asset.size,
        sha256,
    }))
}

fn client() -> io::Result<Client> {
    Client::builder()
        .user_agent(concat!("Unfold/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .redirect(Policy::custom(|attempt| {
            let allowed = matches!(
                attempt.url().host_str(),
                Some(
                    "github.com"
                        | "api.github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                )
            );
            if attempt.previous().len() >= 5 || attempt.url().scheme() != "https" || !allowed {
                attempt.error("Untrusted update redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(io::Error::other)
}

pub fn check() -> io::Result<Option<Update>> {
    check_for(&Version::parse(env!("CARGO_PKG_VERSION")).map_err(io::Error::other)?)
}

fn check_for(current: &Version) -> io::Result<Option<Update>> {
    let response = client()?
        .get(format!(
            "https://api.github.com/repos/{}/releases/latest",
            repository()
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(io::Error::other)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status().map_err(io::Error::other)?;
    let mut body = Vec::new();
    response.take(2 * 1024 * 1024 + 1).read_to_end(&mut body)?;
    if body.len() > 2 * 1024 * 1024 {
        return Err(error("Release metadata exceeds the size limit."));
    }
    let release = serde_json::from_slice(&body).map_err(io::Error::other)?;
    select_release(release, current, repository())
}

fn cache() -> io::Result<PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| error("Windows local application data is unavailable."))?;
    let path = PathBuf::from(root).join("Unfold").join("Updates");
    fs::create_dir_all(&path)?;
    Ok(path)
}

fn lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn next_check() -> u64 {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REGISTRY)
        .and_then(|key| key.get_value("NextCheck"))
        .unwrap_or(0)
}

fn defer_check(seconds: u64) {
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(REGISTRY) {
        let _ = key.set_value("NextCheck", &now().saturating_add(seconds));
    }
}

pub fn record_status(status: &str) {
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(REGISTRY) {
        let _ = key.set_value("Status", &status);
    }
}

pub fn summary() -> String {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REGISTRY)
        .and_then(|key| key.get_value("Status"))
        .unwrap_or_else(|_| "No automatic update check yet.".into())
}

fn registered_installation() -> io::Result<Option<PathBuf>> {
    let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL) {
        Ok(key) => key,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let path: String = key.get_value("InstallLocation")?;
    let path = PathBuf::from(path).canonicalize()?;
    if !path.join("unins000.exe").is_file() {
        return Ok(None);
    }
    Ok(Some(path))
}

pub fn is_installed() -> bool {
    installation_for_this_exe().ok().flatten().is_some()
}

fn installation_for_this_exe() -> io::Result<Option<PathBuf>> {
    let Some(directory) = registered_installation()? else {
        return Ok(None);
    };
    let exe = std::env::current_exe()?.canonicalize()?;
    Ok((exe.parent() == Some(directory.as_path())).then_some(directory))
}

/// All installed UI/engine processes hold a shared lease. Registration commands
/// called by the installer intentionally bypass this lease.
pub fn begin_application() -> io::Result<Option<File>> {
    if installation_for_this_exe()?.is_none() {
        return Ok(None);
    }
    let file = lock_file(&cache()?.join("activity.lock"))?;
    FileExt::lock_shared(&file)?;
    if crate::settings::Settings::load()?.auto_update
        && now() >= next_check()
        && let Err(error) = launch(false)
    {
        record_status(&format!("Could not start update check: {error}"));
    }
    Ok(Some(file))
}

/// Run from a copy so the installer can replace the installed executable.
pub fn launch(manual: bool) -> io::Result<()> {
    let installation = installation_for_this_exe()?
        .ok_or_else(|| error("Automatic installation requires an installed copy of Unfold."))?;
    let root = cache()?;
    let lock = lock_file(&root.join("updater.lock"))?;
    if FileExt::try_lock_exclusive(&lock).is_err() {
        return Ok(());
    }
    let helper = root.join(concat!("worker-", env!("CARGO_PKG_VERSION"), ".exe"));
    if !helper.exists() {
        let mut temporary = tempfile::NamedTempFile::new_in(&root)?;
        io::copy(
            &mut File::open(std::env::current_exe()?)?,
            temporary.as_file_mut(),
        )?;
        temporary.as_file().sync_all()?;
        temporary
            .persist_noclobber(&helper)
            .map_err(io::Error::other)?;
    }
    drop(lock);
    Command::new(helper)
        .arg("--update-worker")
        .arg(installation)
        .arg(if manual { "manual" } else { "auto" })
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}

fn copy_verified(mut reader: impl Read, mut writer: impl Write, update: &Update) -> io::Result<()> {
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > update.size {
            return Err(error("The update exceeds its declared size."));
        }
        hash.update(&buffer[..count]);
        writer.write_all(&buffer[..count])?;
    }
    if total != update.size || hash.finalize().as_slice() != update.sha256 {
        return Err(error(
            "The downloaded update failed its size/SHA-256 check.",
        ));
    }
    Ok(())
}

fn download(update: &Update) -> io::Result<PathBuf> {
    let root = cache()?;
    download_into(update, &root)
}

fn download_into(update: &Update, root: &Path) -> io::Result<PathBuf> {
    let path = root.join(format!("Unfold-Setup-{}-x64.exe", update.version));
    if path.is_file() && copy_verified(File::open(&path)?, io::sink(), update).is_ok() {
        return Ok(path);
    }
    let response = client()?
        .get(&update.url)
        .send()
        .map_err(io::Error::other)?
        .error_for_status()
        .map_err(io::Error::other)?;
    let mut temporary = tempfile::NamedTempFile::new_in(root)?;
    copy_verified(response, temporary.as_file_mut(), update)?;
    temporary.as_file().sync_all()?;
    temporary.persist(&path).map_err(io::Error::other)?;
    Ok(path)
}

fn enabled(manual: bool) -> io::Result<bool> {
    Ok(manual || crate::settings::Settings::load()?.auto_update)
}

fn already_installed(version: &Version) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(UNINSTALL)
        .and_then(|key| key.get_value::<String, _>("DisplayVersion"))
        .ok()
        .and_then(|value| Version::parse(&value).ok())
        .is_some_and(|current| current >= *version)
}

pub fn worker(installation: &Path, manual: bool) -> io::Result<()> {
    let installation = installation.canonicalize()?;
    if registered_installation()?.as_deref() != Some(installation.as_path()) {
        return Err(error(
            "The update target is not the registered Unfold installation.",
        ));
    }
    let root = cache()?;
    let lock = lock_file(&root.join("updater.lock"))?;
    if FileExt::try_lock_exclusive(&lock).is_err() {
        return Ok(());
    }
    if !enabled(manual)? || (!manual && now() < next_check()) {
        return Ok(());
    }
    defer_check(3600); // Network/asset failures retry after an hour, not every launch.
    record_status("Checking GitHub Releases...");
    let Some(update) = check()? else {
        record_status("Up to date. No newer stable release is available.");
        defer_check(DAY);
        return Ok(());
    };
    record_status(&format!("Downloading Unfold {}...", update.version));
    let installer = download(&update)?;
    record_status(&format!(
        "Unfold {} is ready. Close Unfold to install the update.",
        update.version
    ));
    let activity = lock_file(&root.join("activity.lock"))?;
    let deadline = now().saturating_add(6 * 3600);
    loop {
        if !enabled(manual)?
            || registered_installation()?.as_deref() != Some(installation.as_path())
        {
            record_status("Pending update canceled.");
            return Ok(());
        }
        if FileExt::try_lock_exclusive(&activity).is_ok() {
            break;
        }
        if now() >= deadline {
            return Err(error(
                "Update postponed: Unfold remained busy. It will retry later.",
            ));
        }
        thread::sleep(Duration::from_secs(2));
    }
    if already_installed(&update.version) {
        return Ok(());
    }
    // Re-read and hash the exact file immediately before launching it.
    copy_verified(File::open(&installer)?, io::sink(), &update)?;
    record_status(&format!("Installing Unfold {}...", update.version));
    let mut directory_argument = std::ffi::OsString::from("/DIR=");
    directory_argument.push(crate::integration::shell_path(installation.as_os_str()));
    let result = Command::new(&installer)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/SP-",
            "/NORESTART",
            "/NOCLOSEAPPLICATIONS",
            "/NORESTARTAPPLICATIONS",
            "/RESTARTEXITCODE=3010",
        ])
        .arg(directory_argument)
        .arg(format!("/LOG={}", root.join("install.log").display()))
        .creation_flags(0x08000000)
        .status()?;
    match result.code() {
        Some(0) => record_status(&format!("Updated to Unfold {}.", update.version)),
        Some(3010) => record_status("Update installed. Restart Windows to finish replacing files."),
        _ => {
            return Err(error(format!(
                "The update installer failed ({result}). See {}",
                root.join("install.log").display()
            )));
        }
    }
    defer_check(DAY);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Release {
        serde_json::from_value(serde_json::json!({
            "tag_name":"v1.2.3", "draft":false, "prerelease":false,
            "assets":[{"name":"Unfold-Setup-1.2.3-x64.exe", "size":3,
                "browser_download_url":"https://github.com/XEngine/unfold/releases/download/v1.2.3/Unfold-Setup-1.2.3-x64.exe",
                "digest":format!("sha256:{:x}",Sha256::digest(b"abc"))}]
        })).unwrap()
    }
    #[test]
    fn stable_updates_only_and_no_downgrades() {
        let current = Version::new(1, 0, 0);
        assert_eq!(
            select_release(fixture(), &current, "XEngine/unfold")
                .unwrap()
                .unwrap()
                .version,
            Version::new(1, 2, 3)
        );
        assert!(
            select_release(fixture(), &Version::new(1, 2, 3), "XEngine/unfold")
                .unwrap()
                .is_none()
        );
        assert!(
            select_release(fixture(), &Version::new(9, 0, 0), "XEngine/unfold")
                .unwrap()
                .is_none()
        );
        for (draft, prerelease) in [(true, false), (false, true)] {
            let mut release = fixture();
            release.draft = draft;
            release.prerelease = prerelease;
            assert!(
                select_release(release, &current, "XEngine/unfold")
                    .unwrap()
                    .is_none()
            );
        }
    }
    #[test]
    fn reject_untrusted_missing_and_malformed_assets() {
        for mutation in 0..5 {
            let mut release = fixture();
            match mutation {
                0 => {
                    release.assets[0].browser_download_url =
                        "https://evil.example/installer.exe".into()
                }
                1 => release.assets[0].digest = None,
                2 => release.assets[0].digest = Some("sha256:invalid".into()),
                3 => release.assets[0].size = MAX_INSTALLER + 1,
                _ => release.assets.clear(),
            }
            assert!(select_release(release, &Version::new(1, 0, 0), "XEngine/unfold").is_err());
        }
    }
    #[test]
    fn downloaded_bytes_must_match_digest_and_size() {
        let update = select_release(fixture(), &Version::new(1, 0, 0), "XEngine/unfold")
            .unwrap()
            .unwrap();
        let mut output = Vec::new();
        copy_verified(&b"abc"[..], &mut output, &update).unwrap();
        assert_eq!(output, b"abc");
        for bytes in [&b"bad"[..], &b"ab"[..], &b"abcd"[..]] {
            assert!(copy_verified(bytes, io::sink(), &update).is_err());
        }
    }
    #[test]
    fn activity_lock_excludes_updates_but_allows_parallel_operations() {
        let directory = tempfile::tempdir().unwrap();
        let first = lock_file(&directory.path().join("activity.lock")).unwrap();
        let second = lock_file(&directory.path().join("activity.lock")).unwrap();
        let updater = lock_file(&directory.path().join("activity.lock")).unwrap();
        FileExt::try_lock_shared(&first).unwrap();
        FileExt::try_lock_shared(&second).unwrap();
        assert!(FileExt::try_lock_exclusive(&updater).is_err());
        drop(first);
        drop(second);
        FileExt::try_lock_exclusive(&updater).unwrap();
        let operation = lock_file(&directory.path().join("activity.lock")).unwrap();
        assert!(FileExt::try_lock_shared(&operation).is_err());
    }

    #[test]
    #[ignore = "downloads the published GitHub installer; run after publishing a release"]
    fn github_release_download() {
        let update = check_for(&Version::new(0, 0, 0))
            .unwrap()
            .expect("a published stable release");
        let directory = tempfile::tempdir().unwrap();
        let installer = download_into(&update, directory.path()).unwrap();
        assert_eq!(fs::metadata(&installer).unwrap().len(), update.size);
        copy_verified(File::open(&installer).unwrap(), io::sink(), &update).unwrap();
        // The cached path is reverified, not blindly trusted on a later check.
        fs::write(&installer, b"corrupted cache fixture").unwrap();
        let repaired = download_into(&update, directory.path()).unwrap();
        copy_verified(File::open(repaired).unwrap(), io::sink(), &update).unwrap();
        eprintln!(
            "Verified GitHub metadata, installer download, SHA-256, and corrupt-cache recovery for {}",
            update.version
        );
    }
}
