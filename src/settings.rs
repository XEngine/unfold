use std::io;
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub const FORMATS: &[&str] = &[
    ".zip",
    ".zipx",
    ".7z",
    ".rar",
    ".tar",
    ".gz",
    ".gzip",
    ".bz2",
    ".bzip2",
    ".xz",
    ".zst",
    ".zstd",
    ".tgz",
    ".tbz",
    ".tbz2",
    ".txz",
    ".tzst",
    ".lz",
    ".lzma",
    ".lzh",
    ".lha",
    ".z",
    ".taz",
    ".cab",
    ".arj",
    ".ar",
    ".a",
    ".deb",
    ".rpm",
    ".cpio",
    ".wim",
    ".swm",
    ".esd",
    ".iso",
    ".udf",
    ".dmg",
    ".xar",
    ".hfs",
    ".hfsx",
    ".apfs",
    ".cramfs",
    ".squashfs",
    ".scfs",
    ".ext",
    ".ext2",
    ".ext3",
    ".ext4",
    ".fat",
    ".ntfs",
    ".img",
    ".vhd",
    ".vhdx",
    ".vdi",
    ".vmdk",
    ".qcow",
    ".qcow2",
    ".mbr",
    ".gpt",
    ".ihex",
    ".hex",
    ".uefi",
    ".chm",
    ".msi",
    ".nsis",
    ".001",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub recycle_archive: bool,
    pub auto_close: bool,
    pub open_folder: bool,
    pub explorer_progress: bool,
    pub context_menu: bool,
    pub auto_update: bool,
    pub compression_level: u32,
    pub extensions: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recycle_archive: false,
            auto_close: true,
            open_folder: false,
            explorer_progress: true,
            context_menu: true,
            auto_update: true,
            compression_level: 5,
            extensions: FORMATS.iter().map(|s| s.to_string()).collect(),
        }
    }
}

impl Settings {
    pub fn load() -> io::Result<Self> {
        Self::load_at(&RegKey::predef(HKEY_CURRENT_USER))
    }

    fn load_at(root: &RegKey) -> io::Result<Self> {
        let key = match root
            .open_subkey("Software\\Unfold\\Settings")
            .or_else(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    root.open_subkey("Software\\Zip\\Settings")
                } else {
                    Err(error)
                }
            }) {
            Ok(key) => key,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let defaults = Self::default();
        let bool_value = |name: &str, default: bool| -> io::Result<bool> {
            match key.get_value::<u32, _>(name) {
                Ok(value) => Ok(value != 0),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(default),
                Err(e) => Err(e),
            }
        };
        let extensions: Vec<String> = match key.get_value::<Vec<String>, _>("Extensions") {
            Ok(values) => values
                .into_iter()
                .filter(|s| FORMATS.contains(&s.as_str()))
                .collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => defaults.extensions,
            Err(e) => return Err(e),
        };
        let level = key.get_value::<u32, _>("CompressionLevel").unwrap_or(5);
        Ok(Self {
            recycle_archive: bool_value("RecycleArchive", false)?,
            auto_close: bool_value("AutoClose", true)?,
            open_folder: bool_value("OpenFolder", false)?,
            explorer_progress: bool_value("ExplorerProgress", true)?,
            context_menu: bool_value("ContextMenu", true)?,
            auto_update: bool_value("AutoUpdate", true)?,
            compression_level: if [1, 5, 9].contains(&level) { level } else { 5 },
            extensions,
        })
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_at(&RegKey::predef(HKEY_CURRENT_USER))
    }

    fn save_at(&self, root: &RegKey) -> io::Result<()> {
        let (key, _) = root.create_subkey("Software\\Unfold\\Settings")?;
        key.set_value("RecycleArchive", &(self.recycle_archive as u32))?;
        key.set_value("AutoClose", &(self.auto_close as u32))?;
        key.set_value("OpenFolder", &(self.open_folder as u32))?;
        key.set_value("ExplorerProgress", &(self.explorer_progress as u32))?;
        key.set_value("ContextMenu", &(self.context_menu as u32))?;
        key.set_value("AutoUpdate", &(self.auto_update as u32))?;
        key.set_value("CompressionLevel", &self.compression_level)?;
        key.set_value("Extensions", &self.extensions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_preferences_migrate_on_save() {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!("Software\\UnfoldTests\\Migration-{}", std::process::id());
        let (sandbox, _) = root.create_subkey(&path).unwrap();
        let (legacy, _) = sandbox.create_subkey("Software\\Zip\\Settings").unwrap();
        legacy.set_value("AutoClose", &0u32).unwrap();
        legacy.set_value("CompressionLevel", &9u32).unwrap();
        let settings = Settings::load_at(&sandbox).unwrap();
        assert!(!settings.auto_close);
        assert!(settings.explorer_progress);
        assert_eq!(settings.compression_level, 9);
        settings.save_at(&sandbox).unwrap();
        sandbox.delete_subkey_all("Software\\Zip").unwrap();
        assert_eq!(Settings::load_at(&sandbox).unwrap(), settings);
        root.delete_subkey_all(path).unwrap();
    }
    #[test]
    fn preferences_round_trip_without_touching_user_preferences() {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!("Software\\UnfoldTests\\Settings-{}", std::process::id());
        let (sandbox, _) = root.create_subkey(&path).unwrap();
        assert_eq!(Settings::load_at(&sandbox).unwrap(), Settings::default());
        let settings = Settings {
            recycle_archive: true,
            auto_close: false,
            explorer_progress: false,
            extensions: vec![],
            ..Default::default()
        };
        settings.save_at(&sandbox).unwrap();
        assert_eq!(Settings::load_at(&sandbox).unwrap(), settings);
        root.delete_subkey_all(path).unwrap();
    }
}
