//! Opt-in experiment with Explorer's deprecated per-view property cache.
//! This never writes a property store or registers a global property handler.
use super::*;
use windows::{
    Win32::{
        System::Com::{
            CoTaskMemFree,
            StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc},
        },
        UI::Shell::{
            CM_COLUMNINFO, CM_ENUM_VISIBLE, CM_MASK_NAME, CM_MASK_WIDTH, IColumnManager,
            PropertiesSystem::{
                GPS_DEFAULT, IPropertyStore, PSGetPropertyKeyFromName,
                SHGetPropertyStoreFromParsingName,
            },
        },
    },
    core::{HSTRING, w},
};

fn column_key() -> Result<PROPERTYKEY> {
    let mut key = PROPERTYKEY::default();
    unsafe {
        PSGetPropertyKeyFromName(w!("System.Comment"), &mut key)?;
    }
    Ok(key)
}

fn add_column(folder: &FolderWindow, key: &PROPERTYKEY) -> Result<()> {
    unsafe {
        let columns: IColumnManager = folder.view.cast()?;
        let mut visible =
            vec![PROPERTYKEY::default(); columns.GetColumnCount(CM_ENUM_VISIBLE)? as usize];
        columns.GetColumns(CM_ENUM_VISIBLE, &mut visible)?;
        visible.retain(|column| column != key);
        visible.insert(1.min(visible.len()), *key);
        columns.SetColumns(&visible)?;
        let mut info = CM_COLUMNINFO {
            cbSize: std::mem::size_of::<CM_COLUMNINFO>() as u32,
            dwMask: (CM_MASK_NAME.0 | CM_MASK_WIDTH.0) as u32,
            uWidth: 240,
            ..Default::default()
        };
        for (slot, value) in info
            .wszName
            .iter_mut()
            .zip("Extraction (prototype)".encode_utf16())
        {
            *slot = value;
        }
        columns.SetColumnInfo(key, &info)?;
        Ok(())
    }
}

fn set_status(
    folder: &FolderWindow,
    index: i32,
    key: &PROPERTYKEY,
    status: &str,
) -> Result<String> {
    let value = PROPVARIANT::from(status);
    unsafe {
        let item = folder.view.Item(index)?;
        let result = (|| {
            folder.view.SetViewProperty(item, key, &value)?;
            let cached = folder.view.GetViewProperty(item, key)?;
            let converted = PropVariantToStringAlloc(&cached);
            converted.and_then(|string| {
                let result = string.to_string();
                CoTaskMemFree(Some(string.0.cast()));
                Ok(result?)
            })
        })();
        CoTaskMemFree(Some(item.cast()));
        result
    }
}

/// Use disposable samples in TEMP; normal extraction never calls this code.
pub fn run() -> io::Result<PathBuf> {
    let _apartment = Apartment::new().map_err(io::Error::other)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let directory = std::env::temp_dir()
        .join("Unfold")
        .join("ExplorerInlinePrototype")
        .join(format!("{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let files = ["01 Photos.bin", "02 Documents.bin", "03 Music.bin"];
    for file in files {
        std::fs::write(directory.join(file), b"Unfold prototype fixture\n")?;
    }
    let report_path = directory.join("probe-report.txt");
    let mut report = String::from(
        "Unfold Explorer inline progress experiment\nSimulation only; no archive extraction.\n",
    );
    let result = (|| -> Result<()> {
        let folder = open(&directory).map_err(|error| {
            windows::core::Error::new(
                windows::core::HRESULT(0x80004005u32 as i32),
                error.to_string(),
            )
        })?;
        let key = column_key()?;
        add_column(&folder, &key)?;
        thread::sleep(Duration::from_millis(800));
        for (index, file) in files.iter().enumerate() {
            for step in 0..=10 {
                let status = if step == 10 {
                    "Done".to_owned()
                } else {
                    format!("Extracting... {}% (simulated)", step * 10)
                };
                let cached = set_status(&folder, index as i32, &key, &status)?;
                report.push_str(&format!("{file}: set {status:?}, read {cached:?}\n"));
                std::fs::write(&report_path, &report).map_err(|error| {
                    windows::core::Error::new(
                        windows::core::HRESULT(0x80004005u32 as i32),
                        error.to_string(),
                    )
                })?;
                if cached != status {
                    return Err(windows::core::Error::new(
                        windows::core::HRESULT(0x80004005u32 as i32),
                        "Explorer cache did not return the requested status",
                    ));
                }
                thread::sleep(Duration::from_millis(400));
            }
            // Verify the value exists only in this Explorer view, not the file.
            let path = HSTRING::from(directory.join(file).to_string_lossy().as_ref());
            unsafe {
                let store: IPropertyStore =
                    SHGetPropertyStoreFromParsingName(&path, None, GPS_DEFAULT)?;
                let stored = store.GetValue(&key)?;
                let stored_type = stored.vt();
                report.push_str(&format!("{file}: stored property type {stored_type:?}\n"));
                if !stored.is_empty() {
                    return Err(windows::core::Error::new(
                        windows::core::HRESULT(0x80004005u32 as i32),
                        "A status unexpectedly appeared in the file's property store",
                    ));
                }
            }
            if std::fs::read(directory.join(file)).map_err(|error| {
                windows::core::Error::new(
                    windows::core::HRESULT(0x80004005u32 as i32),
                    error.to_string(),
                )
            })? != b"Unfold prototype fixture\n"
            {
                return Err(windows::core::Error::new(
                    windows::core::HRESULT(0x80004005u32 as i32),
                    "The fixture contents changed",
                ));
            }
        }
        report.push_str(
            "All updates read back successfully. Visual confirmation is also required.\n",
        );
        Ok(())
    })();
    if let Err(error) = &result {
        report.push_str(&format!("FAILED: {error}\n"));
    }
    std::fs::write(&report_path, report)?;
    result
        .map_err(|error| io::Error::other(format!("{error}\nReport: {}", report_path.display())))?;
    Ok(report_path)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "opens a real Explorer window with simulated status updates"]
    fn inline_status_probe() {
        let report = super::run().unwrap();
        eprintln!("Probe report: {}", report.display());
        eprintln!("{}", std::fs::read_to_string(report).unwrap());
    }
}
