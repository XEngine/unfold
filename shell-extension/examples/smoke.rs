//! Exercise the actual COM server without changing any default-app associations.
use std::{
    ffi::c_void,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::{Com::*, LibraryLoader::*},
        UI::Shell::*,
    },
    core::*,
};

unsafe fn take_string(value: PWSTR) -> String {
    let result = unsafe { value.to_string().unwrap() };
    unsafe {
        CoTaskMemFree(Some(value.0 as _));
    }
    result
}

fn main() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = run();
    unsafe {
        CoUninitialize();
    }
    result
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let root = PathBuf::from(
        args.first()
            .expect("pass the installation/preview directory"),
    );
    let registered = args.get(1).is_some_and(|arg| arg == "--registered");
    let command: IExplorerCommand = if registered {
        unsafe { CoCreateInstance(&unfold_shell::CLSID_UNFOLD, None, CLSCTX_LOCAL_SERVER)? }
    } else {
        let dll = HSTRING::from(root.join("unfold_shell.dll").as_os_str());
        let module = unsafe { LoadLibraryW(&dll)? };
        let symbol = unsafe { GetProcAddress(module, s!("DllGetClassObject")) }.unwrap();
        let activate: unsafe extern "system" fn(
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT = unsafe { std::mem::transmute(symbol) };
        let mut pointer = std::ptr::null_mut();
        unsafe {
            activate(
                &unfold_shell::CLSID_UNFOLD,
                &IClassFactory::IID,
                &mut pointer,
            )
            .ok()?;
        }
        let factory = unsafe { IClassFactory::from_raw(pointer) };
        unsafe { factory.CreateInstance(None)? }
    };
    assert_eq!(unsafe { take_string(command.GetTitle(None)?) }, "Unfold");
    println!("COM server icon: {}", unsafe {
        take_string(command.GetIcon(None)?)
    });
    assert_eq!(unsafe { command.GetFlags()? }, ECF_HASSUBCOMMANDS.0 as u32);
    let commands = unsafe { command.EnumSubCommands()? };
    let mut children = [None, None, None];
    let mut count = 0;
    unsafe {
        commands.Next(&mut children, Some(&mut count)).ok()?;
    }
    assert_eq!(count, 3);
    let titles: Vec<_> = children
        .iter()
        .map(|child| unsafe { take_string(child.as_ref().unwrap().GetTitle(None).unwrap()) })
        .collect();
    assert_eq!(
        titles,
        ["Extract with Unfold", "Compress to ZIP", "Compress to 7z"]
    );
    let fixture = root.join(format!("menu fixture {}.txt", std::process::id()));
    std::fs::write(&fixture, "Explorer COM fixture").unwrap();
    let item: IShellItem =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(fixture.as_os_str()), None)? };
    let items: IShellItemArray = unsafe { SHCreateShellItemArrayFromShellItem(&item)? };
    assert_eq!(
        unsafe { command.GetState(&items, false)? },
        ECS_ENABLED.0 as u32
    );
    assert_eq!(
        unsafe { children[0].as_ref().unwrap().GetState(&items, false)? },
        ECS_HIDDEN.0 as u32
    );
    assert_eq!(
        unsafe { children[1].as_ref().unwrap().GetState(&items, false)? },
        ECS_ENABLED.0 as u32
    );
    assert_eq!(
        unsafe { children[1].as_ref().unwrap().GetState(None, false)? },
        ECS_ENABLED.0 as u32
    );
    unsafe {
        children[1].as_ref().unwrap().Invoke(None, None)?;
    }
    let output = fixture.with_file_name(format!(
        "{}.zip",
        fixture.file_name().unwrap().to_string_lossy()
    ));
    let deadline = Instant::now() + Duration::from_secs(15);
    while !output.is_file() {
        assert!(
            Instant::now() < deadline,
            "COM Invoke did not create an archive"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(fixture.is_file());
    let archive_item: IShellItem =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(output.as_os_str()), None)? };
    let archive_items: IShellItemArray =
        unsafe { SHCreateShellItemArrayFromShellItem(&archive_item)? };
    assert_eq!(
        unsafe { command.GetState(&archive_items, false)? },
        ECS_ENABLED.0 as u32
    );
    assert_eq!(
        unsafe { children[0].as_ref().unwrap().GetState(None, false)? },
        ECS_ENABLED.0 as u32
    );
    unsafe {
        children[0].as_ref().unwrap().Invoke(None, None)?;
    }
    let extracted = root
        .join(format!(
            "{} (2)",
            fixture.file_name().unwrap().to_string_lossy()
        ))
        .join(fixture.file_name().unwrap());
    let deadline = Instant::now() + Duration::from_secs(15);
    while !extracted.is_file() {
        assert!(
            Instant::now() < deadline,
            "COM extraction did not produce the selected archive's contents"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        std::fs::read_to_string(extracted).unwrap(),
        "Explorer COM fixture"
    );
    println!(
        "PASS: {} COM activation, submenu enumeration, visibility, compression, and extraction",
        if registered { "packaged" } else { "direct DLL" }
    );
    Ok(())
}
