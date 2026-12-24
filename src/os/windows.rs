//! Windows integration: drives, Explorer, Recycle Bin, motion setting.

use super::{Drive, DriveKind, Places};
use raw_window_handle::RawWindowHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::Win32::Foundation::{E_ABORT, HWND, SIZE};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemServices::FILE_SUPPORTS_HARD_LINKS;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, implement, w};

pub const SYSTEM: &str = "Windows";
pub const FILES: &str = "Explorer";
pub const BIN: &str = "Recycle Bin";
pub const COMPUTER: &str = "this PC";
/// Main shortcut key.
pub const MOD: &str = "Ctrl";
pub const DELETE_KEYS: &str = "Delete";
pub const MORE_ACCESS: &str = "Running SauravScope as administrator may show more.";
pub const ERROR_ACCESS_DENIED: &[u32] = &[5];

/// Where preferences are kept.
pub fn settings_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("SauravScope"))
}

pub fn places() -> Places {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let downloads = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.as_ptr().cast()));
            s
        })
    };
    let local = var("LOCALAPPDATA");
    Places {
        downloads,
        temp: local.iter().flat_map(|l| [format!(r"{l}\Temp"), format!(r"{l}\CrashDumps")]).collect(),
        apps: ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(var)
            .collect(),
    }
}

/// Folders where files share storage under several names, so only their total is
/// the same from one scan to the next.
pub fn shared_storage() -> Vec<String> {
    std::env::var("SystemRoot").into_iter().collect()
}

/// Opens a file for reading, but never fetches one from the cloud.
pub fn open_local(path: &str) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL.0 | FILE_FLAG_SEQUENTIAL_SCAN.0)
        .open(path)?;
    let cloud = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    if f.metadata()?.file_attributes() & cloud.0 != 0 {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    Ok(f)
}

/// Asks the system to keep this thread from fetching cloud files. On Windows
/// `open_local` already sees to it.
pub fn never_download() {}

/// Whether a scan of `root` covers a whole drive.
pub fn is_drive(root: &str) -> bool {
    root.len() <= 3
}

/// Short name for a scanned folder.
pub fn root_label(root: &str) -> String {
    let trimmed = root.trim_end_matches('\\');
    trimmed.rsplit('\\').next().filter(|s| !s.is_empty()).unwrap_or(root).to_owned()
}

fn from_wide(b: &[u16]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..end])
}

/// Every drive with a disk in it. Can be slow for a sleeping or disconnected
/// network drive, so call it off the UI thread.
pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let h = HSTRING::from(&root);
            // DRIVE_* values from winbase.h.
            let kind = match unsafe { GetDriveTypeW(&h) } {
                2 => DriveKind::Removable,
                3 | 6 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::Optical,
                _ => return None,
            };
            let (total, free) = disk_space(&root)?;
            let (mut label, mut fs) = ([0u16; 261], [0u16; 64]);
            unsafe {
                let _ = GetVolumeInformationW(&h, Some(&mut label), None, None, None, Some(&mut fs));
            }
            Some(Drive { root, label: from_wide(&label), file_system: from_wide(&fs), kind, total, free })
        })
        .collect()
}

/// Total and free bytes of the volume that holds `path`.
pub fn disk_space(path: &str) -> Option<(u64, u64)> {
    let (mut total, mut free) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path), None, Some(&mut total), Some(&mut free)) }.ok()?;
    Some((total, free))
}

pub fn supports_hard_links(path: &str) -> bool {
    let mut volume = [0u16; 512];
    let mut flags = 0u32;
    unsafe {
        GetVolumePathNameW(&HSTRING::from(path), &mut volume).is_ok()
            && GetVolumeInformationW(PCWSTR(volume.as_ptr()), None, None, None, Some(&mut flags), None).is_ok()
            && flags & FILE_SUPPORTS_HARD_LINKS != 0
    }
}

/// Whether "Animation effects" is turned off in Windows settings.
pub fn prefers_reduced_motion() -> bool {
    let mut on = 1i32;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && on == 0
}

pub fn error_text(code: u32) -> String {
    let m = std::io::Error::from_raw_os_error(code as i32).to_string();
    m.split(" (os error").next().unwrap_or(&m).to_owned()
}

/// Runs `f` on its own thread with COM ready for shell calls.
fn on_shell_thread(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        f();
        if ready {
            CoUninitialize();
        }
    });
}

/// Opens a file or folder with its default app.
pub fn open(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    on_shell_thread(move || {
        let r = unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(&path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
        };
        // Values up to 32 are errors.
        done(if r.0 as usize > 32 { Ok(()) } else { Err("Windows could not open this item.".into()) });
    });
}

/// Opens the parent folder in Explorer with the item selected.
pub fn reveal(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    on_shell_thread(move || {
        let r = unsafe {
            let mut item = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(&path), None, &mut item, 0, None).and_then(|_| {
                let r = SHOpenFolderAndSelectItems(item, None, 0);
                ILFree(Some(item));
                r
            })
        };
        done(r.map_err(|e| e.message().to_string()));
    });
}

/// Opens a terminal in a folder.
pub fn terminal(folder: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // A path given as an argument could be taken for terminal commands, so the
    // folder is passed as the place to start in.
    if std::process::Command::new("wt.exe").args(["-d", "."]).current_dir(folder).spawn().is_ok() {
        return Ok(());
    }
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    std::process::Command::new("powershell.exe")
        .arg("-NoExit")
        .current_dir(folder)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(drop)
        .map_err(|_| "Windows could not open a terminal here.".into())
}

/// Shows the Properties window. Call it from the main thread, which keeps the
/// window alive.
pub fn properties(path: &str) -> Result<(), String> {
    let path = HSTRING::from(path);
    if unsafe { SHObjectProperties(None, SHOP_FILEPATH, &path, PCWSTR::null()) }.as_bool() {
        Ok(())
    } else {
        Err("Windows could not show the properties.".into())
    }
}

/// Dragging out holds everything else up here, so it is never still going on.
pub fn dragging() -> bool {
    false
}

/// Lets the person drop an item in another app. Returns once it is over. They
/// always get a copy, so a slip of the hand never moves anything.
pub fn drag(window: RawWindowHandle, path: &str) -> Result<(), String> {
    let RawWindowHandle::Win32(h) = window else { return Ok(()) };
    let run = || -> windows::core::Result<()> {
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            let allowed = DROPEFFECT_COPY | DROPEFFECT_LINK;
            SHDoDragDrop(Some(HWND(h.hwnd.get() as _)), &data, None, allowed)?;
        }
        Ok(())
    };
    run().map_err(|e| e.message().to_string())
}

fn registry_number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(value)
}

/// Shows a blurred view of what is behind the window, wherever the app leaves it
/// see-through. False if this system cannot, or was told not to.
pub fn glass(window: RawWindowHandle, on: bool) -> bool {
    let RawWindowHandle::Win32(h) = window else { return false };
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let on = on && registry_number(key, w!("EnableTransparency")) != Some(0);
    let kind = if on { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
    // Windows 10 and early Windows 11 do not know this attribute.
    let r = unsafe {
        DwmSetWindowAttribute(HWND(h.hwnd.get() as _), DWMWA_SYSTEMBACKDROP_TYPE, (&raw const kind).cast(), 4)
    };
    on && r.is_ok()
}

/// A small picture of a file: width, height, and premultiplied RGBA. Call it off
/// the UI thread, on one that has called `picture_thread`.
pub fn picture(path: &str, side: u32) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let size = SIZE { cx: side as i32, cy: side as i32 };
        let bitmap = item.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let read = || {
            let mut about = BITMAP::default();
            let len = size_of::<BITMAP>() as i32;
            if GetObjectW(bitmap.into(), len, Some((&raw mut about).cast())) == 0 {
                return None;
            }
            let (w, h) = (about.bmWidth, about.bmHeight.abs());
            if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
                return None;
            }
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Top row first.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let mut px = vec![0u8; w as usize * h as usize * 4];
            let dc = CreateCompatibleDC(None);
            let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            // Pictures with no transparency often come with an empty alpha channel.
            let solid = px.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
            for p in px.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                if solid {
                    p[3] = 255;
                }
            }
            (rows == h).then_some((w as usize, h as usize, px))
        };
        let out = read();
        let _ = DeleteObject(bitmap.into());
        out
    }
}

/// Prepares a thread for calls to `picture`.
pub fn picture_thread() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}

/// A reason not to delete this path, if there is one.
pub fn protected(path: &str) -> Option<&'static str> {
    let norm = |s: &str| s.trim_end_matches('\\').to_lowercase();
    let p = norm(path);
    if p.len() <= 2 {
        return Some("A whole drive cannot be moved to the Recycle Bin.");
    }
    let holds = |outer: &str, inner: &str| inner == outer || inner.starts_with(&format!("{outer}\\"));
    let var = |k: &str| std::env::var(k).ok().map(|v| norm(&v)).filter(|v| !v.is_empty());
    if let Some(sys) = var("SystemRoot")
        && (holds(&sys, &p) || holds(&p, &sys))
    {
        return Some("This is part of Windows.");
    }
    for k in ["USERPROFILE", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"] {
        if let Some(v) = var(k)
            && holds(&p, &v)
        {
            return Some("Windows and your apps need this folder.");
        }
    }
    None
}

/// Moves one item to the Recycle Bin, or fails without deleting anything.
pub fn recycle(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    on_shell_thread(move || {
        let r = recycle_now(&path);
        done(r);
    });
}

/// Deletes one item for good.
pub fn erase(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    on_shell_thread(move || done(erase_now(&path)));
}

fn erase_now(path: &str) -> Result<(), String> {
    if let Some(why) = protected(path) {
        return Err(why.into());
    }
    let there = || std::fs::symlink_metadata(path).is_ok();
    if !there() {
        return Err("It is no longer there.".into());
    }
    let run = || -> windows::core::Result<()> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(
                FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_NO_CONNECTED_ELEMENTS | FOFX_EARLYFAILURE,
            )?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            op.DeleteItem(&item, None)?;
            op.PerformOperations()
        }
    };
    let result = run();
    if !there() {
        return Ok(());
    }
    match result {
        Ok(()) => Err("Windows did not delete the item. It may be in use.".into()),
        Err(e) => Err(e.message().to_string()),
    }
}

/// Moves items one after another. `ready` has the last word on each.
pub fn recycle_all(
    paths: Vec<String>,
    ready: impl Fn(usize) -> Result<(), String> + Send + 'static,
    done: impl FnOnce(Vec<Result<(), String>>) + Send + 'static,
) {
    on_shell_thread(move || {
        done(paths.iter().enumerate().map(|(i, p)| ready(i).and_then(|_| recycle_now(p))).collect());
    });
}

fn recycle_now(path: &str) -> Result<(), String> {
    if let Some(why) = protected(path) {
        return Err(why.into());
    }
    let refused = Arc::new(AtomicBool::new(false));
    let run = || -> windows::core::Result<bool> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_ALLOWUNDO
                    | FOF_NOCONFIRMATION
                    | FOF_WANTNUKEWARNING
                    | FOF_SILENT
                    | FOF_NOERRORUI
                    | FOF_NO_CONNECTED_ELEMENTS
                    | FOFX_EARLYFAILURE,
            )?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let sink: IFileOperationProgressSink = RecycleOnly { refused: refused.clone() }.into();
            op.DeleteItem(&item, &sink)?;
            op.PerformOperations()?;
            Ok(op.GetAnyOperationsAborted()?.as_bool())
        }
    };
    let result = run();
    if refused.load(Relaxed) {
        return Err("The Recycle Bin cannot take this item, so it was not deleted.".into());
    }
    match result {
        Ok(false) if !Path::new(path).exists() => Ok(()),
        Ok(_) => Err("Windows did not move the item. It may be in use.".into()),
        Err(e) => Err(e.message().to_string()),
    }
}

/// Vetoes any delete that Windows would carry out permanently, for example on
/// a drive with no Recycle Bin.
#[implement(IFileOperationProgressSink)]
struct RecycleOnly {
    refused: Arc<AtomicBool>,
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.refused.store(true, Relaxed);
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

// ---- fitting in with the system ----

/// Opens a page of the project in the browser.
pub fn open_page(url: &'static str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
}

/// Where files are kept that can be made again.
pub fn cache_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SauravScope"))
}

fn write_registry(key: &str, name: &str, value: &str) -> bool {
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let size = data.len() as u32 * 2;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(data.as_ptr().cast()), size) }.is_ok()
}

fn read_registry(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut data = [0u16; 2048];
    let mut size = size_of_val(&data) as u32;
    let out = Some(data.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, out, Some(&mut size)) }
        .is_ok()
        .then(|| from_wide(&data))
}

fn this_exe() -> Option<String> {
    Some(std::env::current_exe().ok()?.to_string_lossy().into_owned())
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MENUS: [&str; 3] = [
    r"Software\Classes\Directory\shell\SauravScope",
    r"Software\Classes\Directory\Background\shell\SauravScope",
    r"Software\Classes\Drive\shell\SauravScope",
];

/// Whether the app starts quietly when the person signs in.
pub fn autostart() -> bool {
    read_registry(RUN, "SauravScope").is_some()
}

pub fn set_autostart(on: bool) -> bool {
    if on {
        this_exe().is_some_and(|exe| write_registry(RUN, "SauravScope", &format!("\"{exe}\" --background")))
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("SauravScope")) }.is_ok()
    }
}

/// Whether folders have a “Scan with SauravScope” command in Explorer.
pub fn folder_menu() -> bool {
    read_registry(&format!(r"{}\command", MENUS[0]), "").is_some()
}

pub fn set_folder_menu(on: bool) -> bool {
    let Some(exe) = this_exe() else { return false };
    MENUS.iter().all(|key| {
        if on {
            write_registry(key, "", "Scan with SauravScope")
                && write_registry(key, "Icon", &exe)
                && write_registry(&format!(r"{key}\command"), "", &format!("\"{exe}\" \"%V\""))
        } else {
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(*key)) }.is_ok()
        }
    })
}

/// Points both of the above at this copy of the app, if it was moved.
pub fn refresh_integration() {
    let Some(exe) = this_exe() else { return };
    let moved = |v: Option<String>| v.is_some_and(|v| !v.contains(&exe));
    if moved(read_registry(RUN, "SauravScope")) {
        set_autostart(true);
    }
    if moved(read_registry(&format!(r"{}\command", MENUS[0]), "")) {
        set_folder_menu(true);
    }
}

/// Takes the app out of the system's settings again.
pub fn forget_integration() {
    if autostart() {
        set_autostart(false);
    }
    if folder_menu() {
        set_folder_menu(false);
    }
}

/// Rounds the corners of a window without a title bar, where the system does so.
pub fn round_corners(window: RawWindowHandle) {
    if let RawWindowHandle::Win32(h) = window {
        let v = DWMWCP_ROUND;
        unsafe {
            let window = HWND(h.hwnd.get() as _);
            let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const v).cast(), 4);
        }
    }
}
