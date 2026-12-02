//! Explorer owns its file rows. We show arriving files and taskbar progress, never
//! inject controls into Explorer or change the user's global folder defaults.
pub mod prototype;
use crate::progress::{Progress, Shared};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, PROPERTYKEY},
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IServiceProvider,
            },
            Variant::VARIANT,
        },
        UI::Shell::{
            FVM_DETAILS, Folder2, IFolderView2, IShellBrowser, IShellFolderViewDual2,
            IShellWindows, ITaskbarList3, IWebBrowser2, SID_STopLevelBrowser, ShellWindows,
            TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TaskbarList,
        },
    },
    core::{Interface, Result},
};

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

struct FolderWindow {
    browser: IWebBrowser2,
    view: IFolderView2,
    path: PathBuf,
    hwnd: HWND,
    taskbar: Option<ITaskbarList3>,
}

impl FolderWindow {
    fn path(browser: &IWebBrowser2) -> Result<PathBuf> {
        unsafe {
            let document: IShellFolderViewDual2 = browser.Document()?.cast()?;
            let folder: Folder2 = document.Folder()?.cast()?;
            Ok(PathBuf::from(folder.Self_()?.Path()?.to_string()))
        }
    }

    fn find(path: &Path) -> Result<Self> {
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            for index in 0..windows.Count()? {
                let candidate = (|| -> Result<Self> {
                    let browser: IWebBrowser2 = windows.Item(&VARIANT::from(index))?.cast()?;
                    if Self::path(&browser)?.canonicalize().ok().as_deref() != Some(path) {
                        return Err(windows::core::Error::from_win32());
                    }
                    let provider: IServiceProvider = browser.cast()?;
                    let shell: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
                    let view = shell.QueryActiveShellView()?.cast()?;
                    let hwnd = HWND(browser.HWND()?.0 as *mut _);
                    let taskbar: Option<ITaskbarList3> =
                        CoCreateInstance(&TaskbarList, None, CLSCTX_ALL).ok();
                    if let Some(taskbar) = &taskbar {
                        let _ = taskbar.HrInit();
                    }
                    Ok(Self {
                        browser,
                        view,
                        path: path.to_owned(),
                        hwnd,
                        taskbar,
                    })
                })();
                if let Ok(window) = candidate {
                    return Ok(window);
                }
            }
        }
        Err(windows::core::Error::from_win32())
    }

    fn configure(&self) -> Result<()> {
        unsafe {
            // A null grouping key is Explorer's "Group by: None". Do not lock
            // grouping with FWF_NOGROUPING: the user can still change the view.
            self.view.SetGroupBy(&PROPERTYKEY::default(), true)?;
            self.view.SetCurrentViewMode(FVM_DETAILS.0 as u32)?;
            self.view.SetSortColumns(&[])?;
        }
        Ok(())
    }

    fn progress(&self, progress: &Progress) {
        if let Some(taskbar) = &self.taskbar {
            // A window may have navigated elsewhere while extraction continues.
            let still_here = Self::path(&self.browser)
                .ok()
                .and_then(|p| p.canonicalize().ok())
                .as_ref()
                == Some(&self.path);
            unsafe {
                if !still_here || progress.done {
                    let _ = taskbar.SetProgressState(self.hwnd, TBPF_NOPROGRESS);
                } else {
                    let _ = taskbar.SetProgressValue(self.hwnd, progress.percent as u64, 100);
                    let _ = taskbar.SetProgressState(
                        self.hwnd,
                        if progress.needs_password {
                            TBPF_PAUSED
                        } else {
                            TBPF_NORMAL
                        },
                    );
                }
            }
        }
    }
}

impl Drop for FolderWindow {
    fn drop(&mut self) {
        if let Some(taskbar) = &self.taskbar {
            unsafe {
                let _ = taskbar.SetProgressState(self.hwnd, TBPF_NOPROGRESS);
            }
        }
    }
}

fn open(path: &Path) -> io::Result<FolderWindow> {
    crate::integration::open(path.as_os_str())?;
    let path = path.canonicalize()?;
    let start = Instant::now();
    loop {
        if let Ok(window) = FolderWindow::find(&path) {
            window.configure().map_err(io::Error::other)?;
            return Ok(window);
        }
        if start.elapsed() >= Duration::from_secs(5) {
            return Err(io::Error::other(
                "Explorer did not expose the destination folder view.",
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

pub fn open_destination(path: &Path) -> io::Result<()> {
    let _apartment = Apartment::new().map_err(io::Error::other)?;
    open(path).map(|_| ())
}

/// Keep shell COM calls off the engine and GPUI threads. A fast extraction still
/// opens its final folder; failure to attach Explorer falls back to the dialog.
pub fn watch(state: Shared, cancel: Arc<AtomicBool>) {
    let Ok(_apartment) = Apartment::new() else {
        state.lock().unwrap().show_dialog = true;
        state.lock().unwrap().explorer_ready = true;
        return;
    };
    let mut destination = String::new();
    let mut window = None;
    loop {
        let progress = state.lock().unwrap().clone();
        let pending = state.lock().unwrap().explorer_destinations.pop_front();
        if let Some(path) = pending
            && path != destination
            && Path::new(&path).is_dir()
        {
            destination = path;
            window = None;
            match open(Path::new(&destination)) {
                Ok(folder) => window = Some(folder),
                Err(_) => state.lock().unwrap().show_dialog = true,
            }
            state.lock().unwrap().explorer_ready = true;
        }
        if let Some(window) = &window {
            window.progress(&progress);
        }
        let mut latest = state.lock().unwrap();
        if (latest.done && latest.explorer_destinations.is_empty())
            || (!latest.done && cancel.load(Ordering::Relaxed))
        {
            latest.explorer_ready = true;
            break;
        }
        drop(latest);
        // An encrypted archive may reject its password before Explorer sees
        // the (still empty) destination; do not block its password prompt.
        if progress.needs_password && !Path::new(&progress.destination).is_dir() {
            state.lock().unwrap().explorer_ready = true;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opens a real Explorer window; run explicitly on an interactive desktop"]
    fn explorer_details_view_without_grouping() {
        let path = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("explorer-test-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let _apartment = Apartment::new().unwrap();
        let folder = open(&path).unwrap();
        unsafe {
            assert_eq!(
                folder.view.GetCurrentViewMode().unwrap(),
                FVM_DETAILS.0 as u32
            );
            let mut key = PROPERTYKEY::default();
            folder.view.GetGroupBy(&mut key, None).unwrap();
            assert_eq!(key, PROPERTYKEY::default());
            assert_eq!(folder.view.GetSortColumnCount().unwrap(), 0);
            for name in ["zulu", "alpha", "middle"] {
                std::fs::write(path.join(name), "fixture").unwrap();
                thread::sleep(Duration::from_millis(400));
            }
            thread::sleep(Duration::from_secs(1));
            let mut names = Vec::new();
            for index in 0..3 {
                let item: windows::Win32::UI::Shell::IShellItem =
                    folder.view.GetItem(index).unwrap();
                let name = item
                    .GetDisplayName(windows::Win32::UI::Shell::SIGDN_NORMALDISPLAY)
                    .unwrap();
                names.push(name.to_string().unwrap());
                windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
            }
            assert_eq!(names, ["zulu", "alpha", "middle"]);
            assert_eq!(folder.view.GetSortColumnCount().unwrap(), 0);
            let taskbar = folder.taskbar.as_ref().expect("Taskbar COM service");
            taskbar.SetProgressValue(folder.hwnd, 42, 100).unwrap();
            taskbar.SetProgressState(folder.hwnd, TBPF_NORMAL).unwrap();
            taskbar
                .SetProgressState(folder.hwnd, TBPF_NOPROGRESS)
                .unwrap();
            folder.browser.Quit().unwrap();
        }
        drop(folder);
        for name in ["zulu", "alpha", "middle"] {
            std::fs::remove_file(path.join(name)).unwrap();
        }
        std::fs::remove_dir(path).unwrap();
    }
}
