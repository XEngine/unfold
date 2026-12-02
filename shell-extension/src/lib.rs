//! Lightweight Explorer COM server. Never starts 7-Zip or reads archive contents
//! while Explorer constructs a menu; Invoke starts the separate Unfold app.
#![allow(non_snake_case)]
use std::{
    ffi::{OsString, c_void},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::*},
        UI::Shell::*,
    },
    core::*,
};

#[allow(dead_code)]
#[path = "../../src/settings.rs"]
mod settings;

pub const CLSID_UNFOLD: GUID = GUID::from_u128(0xa863e2a3_6a2e_4e34_a305_fadc3f881571);
static OBJECTS: AtomicUsize = AtomicUsize::new(0);
static LOCKS: AtomicUsize = AtomicUsize::new(0);
struct Lifetime;
impl Lifetime {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy)]
enum Action {
    Menu,
    Extract,
    Zip,
    SevenZip,
}

#[implement(IExplorerCommand)]
struct ExplorerCommand {
    action: Action,
    selection: Arc<Mutex<Option<PathBuf>>>,
    _lifetime: Lifetime,
}
impl ExplorerCommand {
    fn create(action: Action) -> IExplorerCommand {
        Self::with_selection(action, Arc::new(Mutex::new(None)))
    }
    fn with_selection(action: Action, selection: Arc<Mutex<Option<PathBuf>>>) -> IExplorerCommand {
        Self {
            action,
            selection,
            _lifetime: Lifetime::new(),
        }
        .into()
    }
}

fn duplicate(value: &str) -> Result<PWSTR> {
    let text: Vec<_> = value.encode_utf16().chain(Some(0)).collect();
    let allocation = unsafe { CoTaskMemAlloc(text.len() * 2) } as *mut u16;
    if allocation.is_null() {
        return Err(E_OUTOFMEMORY.into());
    }
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), allocation, text.len());
    }
    Ok(PWSTR(allocation))
}

fn executable() -> Result<PathBuf> {
    let mut module = HMODULE::default();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(DllGetClassObject as *const () as *const u16),
            &mut module,
        )?;
    }
    let mut buffer = vec![0; 32768];
    let length = unsafe { GetModuleFileNameW(Some(module), &mut buffer) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(Error::from_win32());
    }
    let module = PathBuf::from(OsString::from_wide(&buffer[..length]));
    Ok(module
        .parent()
        .ok_or_else(|| Error::from(E_FAIL))?
        .join("unfold.exe"))
}

fn selected_path(items: Ref<'_, IShellItemArray>) -> Result<PathBuf> {
    let items = items.ok()?;
    if unsafe { items.GetCount()? } != 1 {
        return Err(E_INVALIDARG.into());
    }
    let item = unsafe { items.GetItemAt(0)? };
    let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH)? };
    let path = unsafe { name.to_string() };
    unsafe {
        CoTaskMemFree(Some(name.0 as _));
    }
    Ok(PathBuf::from(path.map_err(|_| Error::from(E_INVALIDARG))?))
}

fn enabled(action: Action, path: Option<&std::path::Path>, options: &settings::Settings) -> bool {
    if !options.context_menu {
        return false;
    }
    let Some(path) = path else {
        return false;
    };
    match action {
        Action::Menu | Action::Zip | Action::SevenZip => path.file_name().is_some(),
        Action::Extract => path.extension().is_some_and(|extension| {
            let extension = format!(".{}", extension.to_string_lossy().to_ascii_lowercase());
            options.extensions.contains(&extension)
        }),
    }
}

impl IExplorerCommand_Impl for ExplorerCommand_Impl {
    fn GetTitle(&self, _: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        duplicate(match self.action {
            Action::Menu => "Unfold",
            Action::Extract => "Extract with Unfold",
            Action::Zip => "Compress to ZIP",
            Action::SevenZip => "Compress to 7z",
        })
    }
    fn GetIcon(&self, _: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        duplicate(&format!("\"{}\",0", executable()?.display()))
    }
    fn GetToolTip(&self, _: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(GUID::from_u128(
            0xa863e2a3_6a2e_4e34_a305_fadc3f881571 + self.action as u128,
        ))
    }
    fn GetState(&self, items: Ref<'_, IShellItemArray>, _: BOOL) -> Result<u32> {
        let mut cached = self.selection.lock().map_err(|_| Error::from(E_FAIL))?;
        if items.is_some() {
            *cached = selected_path(items).ok();
        }
        let path = cached.clone();
        drop(cached);
        let active = settings::Settings::load()
            .is_ok_and(|settings| enabled(self.action, path.as_deref(), &settings));
        Ok(if active {
            ECS_ENABLED.0 as u32
        } else {
            ECS_HIDDEN.0 as u32
        })
    }
    fn Invoke(&self, items: Ref<'_, IShellItemArray>, _: Ref<'_, IBindCtx>) -> Result<()> {
        if matches!(self.action, Action::Menu) {
            return Err(E_NOTIMPL.into());
        }
        let path = if items.is_some() {
            selected_path(items)?
        } else {
            self.selection
                .lock()
                .map_err(|_| Error::from(E_FAIL))?
                .clone()
                .ok_or_else(|| Error::from(E_INVALIDARG))?
        };
        let settings = settings::Settings::load().map_err(|_| Error::from(E_FAIL))?;
        if !enabled(self.action, Some(&path), &settings) {
            return Err(E_ACCESSDENIED.into());
        }
        let mut command = Command::new(executable()?);
        match self.action {
            Action::Zip => {
                command.arg("--compress-zip");
            }
            Action::SevenZip => {
                command.arg("--compress-7z");
            }
            _ => {}
        }
        use std::os::windows::process::CommandExt;
        command
            .arg(&path)
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| Error::from(E_FAIL))?;
        Ok(())
    }
    fn GetFlags(&self) -> Result<u32> {
        Ok(if matches!(self.action, Action::Menu) {
            ECF_HASSUBCOMMANDS.0 as u32
        } else {
            ECF_DEFAULT.0 as u32
        })
    }
    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        if !matches!(self.action, Action::Menu) {
            return Err(E_NOTIMPL.into());
        }
        Ok(CommandEnumerator::create(0, self.selection.clone()))
    }
}

#[implement(IEnumExplorerCommand)]
struct CommandEnumerator {
    position: Mutex<usize>,
    selection: Arc<Mutex<Option<PathBuf>>>,
    _lifetime: Lifetime,
}
impl CommandEnumerator {
    fn create(position: usize, selection: Arc<Mutex<Option<PathBuf>>>) -> IEnumExplorerCommand {
        Self {
            position: Mutex::new(position),
            selection,
            _lifetime: Lifetime::new(),
        }
        .into()
    }
}
impl IEnumExplorerCommand_Impl for CommandEnumerator_Impl {
    fn Next(
        &self,
        count: u32,
        output: *mut Option<IExplorerCommand>,
        fetched: *mut u32,
    ) -> HRESULT {
        if output.is_null() || (fetched.is_null() && count != 1) {
            return E_POINTER;
        }
        let Ok(mut position) = self.position.lock() else {
            return E_FAIL;
        };
        let actions = [Action::Extract, Action::Zip, Action::SevenZip];
        let mut written = 0;
        while written < count && *position < actions.len() {
            unsafe {
                output
                    .add(written as usize)
                    .write(Some(ExplorerCommand::with_selection(
                        actions[*position],
                        self.selection.clone(),
                    )));
            }
            *position += 1;
            written += 1;
        }
        if !fetched.is_null() {
            unsafe {
                fetched.write(written);
            }
        }
        if written == count { S_OK } else { S_FALSE }
    }
    fn Skip(&self, count: u32) -> Result<()> {
        let mut position = self.position.lock().map_err(|_| Error::from(E_FAIL))?;
        *position = position.saturating_add(count as usize).min(3);
        Ok(())
    }
    fn Reset(&self) -> Result<()> {
        *self.position.lock().map_err(|_| Error::from(E_FAIL))? = 0;
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        Ok(CommandEnumerator::create(
            *self.position.lock().map_err(|_| Error::from(E_FAIL))?,
            self.selection.clone(),
        ))
    }
}

#[implement(IClassFactory)]
struct Factory {
    _lifetime: Lifetime,
}
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        output: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if iid.is_null() || output.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            output.write(std::ptr::null_mut());
        }
        let command = ExplorerCommand::create(Action::Menu);
        unsafe { command.query(iid, output).ok() }
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = LOCKS.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        }
        Ok(())
    }
}

/// Standard COM activation entry point. Validates caller pointers before use.
/// # Safety
/// Caller must supply valid pointers according to the COM DllGetClassObject ABI.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    output: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || output.is_null() {
        return E_POINTER;
    }
    unsafe {
        output.write(std::ptr::null_mut());
    }
    if unsafe { *class } != CLSID_UNFOLD {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory {
        _lifetime: Lifetime::new(),
    }
    .into();
    unsafe { factory.query(iid, output) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, enabled, settings};
    use std::path::Path;
    #[test]
    fn menu_respects_settings_and_file_types() {
        let mut options = settings::Settings::default();
        assert!(enabled(
            Action::Extract,
            Some(Path::new("photos.zip")),
            &options
        ));
        assert!(!enabled(
            Action::Extract,
            Some(Path::new("video.mp4")),
            &options
        ));
        assert!(enabled(Action::Zip, Some(Path::new("video.mp4")), &options));
        assert!(!enabled(Action::Menu, None, &options));
        options.context_menu = false;
        assert!(!enabled(
            Action::Zip,
            Some(Path::new("video.mp4")),
            &options
        ));
    }
}
