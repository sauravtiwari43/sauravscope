//! Icon beside the clock, search shortcut and notifications on Windows.

use super::{keep_watch, launch, wanted};
use crate::finder;
use crate::settings::Settings;
use sauravscope::shortcut::{Key, Shortcut};
use sauravscope::{format, os};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("SauravScopeTray");
const FROM_ICON: u32 = WM_APP + 1;
const TELL: u32 = WM_APP + 2;
const HOTKEY: i32 = 1;
const TIMER: usize = 1;

struct State {
    settings: Settings,
    changed: Option<SystemTime>,
    /// The shortcut that works now, or was last refused.
    shortcut: String,
    /// The drive the last message was about.
    about: String,
    restarted: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn existing() -> Option<HWND> {
    unsafe { FindWindowW(CLASS, None) }.ok().filter(|w| !w.is_invalid())
}

/// Ends the copy that is running, if any, and waits for it.
pub fn stop() {
    for _ in 0..30 {
        let Some(w) = existing() else { return };
        let _ = unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn icon(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn put(text: &str, into: &mut [u16]) {
    // Never cuts a character in half.
    let mut n = 0;
    for c in text.chars() {
        if n + c.len_utf16() >= into.len() {
            break;
        }
        n += c.encode_utf16(&mut into[n..]).len();
    }
    into[n] = 0;
}

fn add_icon(window: HWND) {
    let mut d = icon(window);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = FROM_ICON;
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        // The build puts the app's icon under this number.
        d.hIcon = LoadIconW(Some(module.into()), PCWSTR(1 as _))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        put("SauravScope", &mut d.szTip);
        // The taskbar may not be there yet right after signing in.
        for _ in 0..20 {
            if Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn tell(window: HWND, title: &str, text: &str) {
    let mut d = icon(window);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
    put(title, &mut d.szInfoTitle);
    put(text, &mut d.szInfo);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

fn register(window: HWND, s: &Shortcut) -> bool {
    let mut m = MOD_NOREPEAT;
    for (on, flag) in [(s.ctrl, MOD_CONTROL), (s.alt, MOD_ALT), (s.shift, MOD_SHIFT), (s.cmd, MOD_WIN)] {
        if on {
            m |= flag;
        }
    }
    let key = match s.key {
        Key::Char(c) => c as u32,
        Key::F(n) => VK_F1.0 as u32 + n as u32 - 1,
    };
    unsafe { RegisterHotKey(Some(window), HOTKEY, m, key) }.is_ok()
}

/// Follows the settings. The app writes them, this reads them.
fn follow(window: HWND, state: &mut State) {
    let want = if state.settings.anywhere { state.settings.shortcut.as_str() } else { "" };
    if want != state.shortcut {
        let _ = unsafe { UnregisterHotKey(Some(window), HOTKEY) };
        state.shortcut = want.to_owned();
        if let Some(s) = Shortcut::parse(want)
            && !register(window, &s)
        {
            state.about.clear();
            tell(
                window,
                &format!("{want} is taken"),
                "Another app uses this shortcut. Choose a different one in SauravScope's settings.",
            );
        }
    }
}

/// Opens the search window, or closes it if it is open.
fn search() {
    unsafe {
        if let Ok(w) = FindWindowW(None, &HSTRING::from(finder::TITLE)) {
            let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0));
        } else {
            // Lets the new window come to the front.
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            launch(&["--search"]);
        }
    }
}

fn menu(window: HWND) {
    let shortcut = STATE.with_borrow(|s| s.as_ref().map(|s| s.shortcut.clone()).unwrap_or_default());
    let picked = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str| AppendMenuW(m, MF_STRING, id, &HSTRING::from(text));
        let _ = add(1, "Open SauravScope");
        let _ = add(2, &if shortcut.is_empty() { "Search files".into() } else { format!("Search files\t{shortcut}") });
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for d in os::drives().iter().filter(|d| d.kind == os::DriveKind::Fixed) {
            let text = format!("{}  {} free", d.root.trim_end_matches('\\'), format::bytes(d.free));
            let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, &HSTRING::from(text));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = add(3, "Quit");
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu stays open when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = DestroyMenu(m);
        picked.0
    };
    match picked {
        1 => {
            let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            launch(&[]);
        }
        2 => search(),
        3 => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

unsafe extern "system" fn handle(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => search(),
        FROM_ICON => match l.0 as u32 {
            WM_LBUTTONUP => {
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                launch(&[]);
            }
            WM_RBUTTONUP => menu(window),
            NIN_BALLOONUSERCLICK => {
                let about = STATE.with_borrow(|s| s.as_ref().map(|s| s.about.clone()).unwrap_or_default());
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                if about.is_empty() {
                    launch(&[]);
                } else {
                    launch(&["--changes", &about]);
                }
            }
            _ => {}
        },
        TELL => {
            let m = unsafe { Box::from_raw(l.0 as *mut (String, String, String)) };
            tell(window, &m.0, &m.1);
            STATE.with_borrow_mut(|s| s.as_mut().unwrap().about = m.2);
        }
        WM_TIMER => STATE.with_borrow_mut(|s| {
            let s = s.as_mut().unwrap();
            let changed = Settings::changed();
            if changed != s.changed {
                s.changed = changed;
                s.settings = Settings::load();
                follow(window, s);
            }
            if !wanted(&s.settings) {
                unsafe { PostQuitMessage(0) };
            }
        }),
        WM_CLOSE | WM_ENDSESSION => unsafe { PostQuitMessage(0) },
        _ => {
            let restarted = STATE.with_borrow(|s| s.as_ref().map_or(0, |s| s.restarted));
            if msg == restarted && msg != 0 {
                // Explorer was restarted and forgot every icon.
                add_icon(window);
            } else {
                return unsafe { DefWindowProcW(window, msg, w, l) };
            }
        }
    }
    LRESULT(0)
}

/// Runs until it is no longer wanted, or the person quits it.
pub fn run() {
    if existing().is_some() {
        return;
    }
    let window = unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: module.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("SauravScope tray"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
    };
    let Ok(window) = window else { return };
    add_icon(window);
    let mut state = State {
        settings: Settings::load(),
        changed: Settings::changed(),
        shortcut: String::new(),
        about: String::new(),
        restarted: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    follow(window, &mut state);
    STATE.set(Some(state));
    unsafe { SetTimer(Some(window), TIMER, 2000, None) };

    let stop = Arc::new(AtomicBool::new(false));
    let (ends, to) = (stop.clone(), window.0 as isize);
    let watcher = std::thread::spawn(move || {
        // Scans here give way to everything else.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        keep_watch(&ends, |title, text, root| {
            let m = Box::into_raw(Box::new((title, text, root)));
            unsafe {
                if PostMessageW(Some(HWND(to as _)), TELL, WPARAM(0), LPARAM(m as isize)).is_err() {
                    drop(Box::from_raw(m));
                }
            }
        });
    });

    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon(window));
        let _ = DestroyWindow(window);
    }
    stop.store(true, Relaxed);
    let started = Instant::now();
    while !watcher.is_finished() && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
}
