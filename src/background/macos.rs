//! Menu bar icon, search shortcut and notifications on the Mac.

use super::{keep_watch, launch, wanted};
use crate::settings::Settings;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObject, Sel};
use objc2::{AnyThread, class, define_class, msg_send, sel};
use objc2_foundation::NSString;
use sauravscope::shortcut::{Key, Shortcut};
use sauravscope::{format, os};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

const NAME: &str = "background.lock";

#[repr(C)]
struct HotKeyId {
    signature: u32,
    id: u32,
}
#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}
type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        n: usize,
        kinds: *const EventKind,
        data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
}

struct State {
    settings: Settings,
    changed: Option<SystemTime>,
    shortcut: String,
    key: *mut c_void,
    space: Retained<AnyObject>,
    ticks: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Ends the copy that is running, if any.
pub fn stop() {
    os::end(NAME);
}

/// Position of a key on the keyboard, as Carbon counts them.
fn code(key: Key) -> Option<u32> {
    const LETTERS: [u32; 26] =
        [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    const DIGITS: [u32; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const F: [u32; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
    Some(match key {
        Key::Char(' ') => 49,
        Key::Char(c) if c.is_ascii_digit() => DIGITS[c as usize - '0' as usize],
        Key::Char(c) if c.is_ascii_uppercase() => LETTERS[c as usize - 'A' as usize],
        Key::F(n @ 1..=12) => F[n as usize - 1],
        _ => return None,
    })
}

unsafe extern "C" fn pressed(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    launch(&["--search"]);
    0
}

fn follow(s: &mut State) {
    let want = if s.settings.anywhere { s.settings.shortcut.clone() } else { String::new() };
    if want == s.shortcut {
        return;
    }
    if !s.key.is_null() {
        unsafe { UnregisterEventHotKey(s.key) };
        s.key = null_mut();
    }
    s.shortcut = want.clone();
    let Some(k) = Shortcut::parse(&want) else { return };
    let modifiers = [(k.cmd, 0x100), (k.shift, 0x200), (k.alt, 0x800), (k.ctrl, 0x1000)];
    let modifiers = modifiers.iter().filter(|m| m.0).map(|m| m.1).sum();
    let id = HotKeyId { signature: u32::from_be_bytes(*b"SrvS"), id: 1 };
    let ok = code(k.key).is_some_and(|c| unsafe {
        RegisterEventHotKey(c, modifiers, id, GetApplicationEventTarget(), 0, &mut s.key) == 0
    });
    if !ok {
        os::notify(&format!("{want} is taken"), "Choose a different search shortcut in SauravScope's settings.");
    }
}

fn space() -> String {
    let free = os::disk_space("/").map_or(0, |d| d.1);
    format!("{} free", format::bytes(free))
}

fn quit() {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, terminate: null::<AnyObject>()];
    }
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "SauravScopeMenu"]
    struct Menu;

    impl Menu {
        #[unsafe(method(openApp:))]
        fn open_app(&self, _: *mut AnyObject) {
            launch(&[]);
        }
        #[unsafe(method(openSearch:))]
        fn open_search(&self, _: *mut AnyObject) {
            launch(&["--search"]);
        }
        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _: *mut AnyObject) {
            quit();
        }
        #[unsafe(method(tick:))]
        fn tick(&self, _: *mut AnyObject) {
            let end = STATE.with_borrow_mut(|s| {
                let Some(s) = s else { return false };
                s.ticks += 1;
                if s.ticks % 30 == 0 {
                    let _: () = unsafe { msg_send![&*s.space, setTitle: &*NSString::from_str(&space())] };
                }
                let changed = Settings::changed();
                if changed != s.changed {
                    s.changed = changed;
                    s.settings = Settings::load();
                    follow(s);
                }
                !wanted(&s.settings)
            });
            if end {
                quit();
            }
        }
    }
);

/// Runs until it is no longer wanted, or the person quits it.
pub fn run() {
    if os::claim(NAME).is_err() {
        return;
    }
    let watch = AtomicBool::new(false);
    std::thread::spawn(move || {
        // Scans here give way to everything else.
        unsafe { libc::setpriority(libc::PRIO_DARWIN_THREAD as _, 0, libc::PRIO_DARWIN_BG) };
        keep_watch(&watch, |title, text, _| os::notify(&title, &text));
    });
    autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: Bool = msg_send![app, setActivationPolicy: 1isize];
        let target: Retained<Menu> = msg_send![Menu::alloc(), init];
        os::answer_service(|| {
            if let Some(folder) = os::asked_folder() {
                launch(&[&folder]);
            }
        });
        let empty = NSString::from_str("");

        let bar: *mut AnyObject = msg_send![class!(NSStatusBar), systemStatusBar];
        let item: Retained<AnyObject> = msg_send![bar, statusItemWithLength: -1.0f64];
        let button: *mut AnyObject = msg_send![&*item, button];
        let icon: *mut AnyObject = msg_send![
            class!(NSImage),
            imageWithSystemSymbolName: &*NSString::from_str("square.grid.2x2.fill"),
            accessibilityDescription: &*NSString::from_str("SauravScope")
        ];
        if icon.is_null() {
            let _: () = msg_send![button, setTitle: &*NSString::from_str("SauravScope")];
        } else {
            let _: () = msg_send![button, setImage: icon];
        }

        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let add = |title: &str, action: Option<Sel>| -> Retained<AnyObject> {
            let i: Retained<AnyObject> = msg_send![
                &*menu,
                addItemWithTitle: &*NSString::from_str(title),
                action: action,
                keyEquivalent: &*empty
            ];
            let _: () = msg_send![&*i, setTarget: &*target];
            i
        };
        add("Open SauravScope", Some(sel!(openApp:)));
        add("Search files", Some(sel!(openSearch:)));
        let line: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
        let _: () = msg_send![&*menu, addItem: line];
        let free = add(&space(), None);
        let line: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
        let _: () = msg_send![&*menu, addItem: line];
        add("Quit", Some(sel!(quitApp:)));
        let _: () = msg_send![&*item, setMenu: &*menu];

        // 'keyb' and 5 stand for a pressed shortcut.
        let kind = EventKind { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
        InstallEventHandler(GetApplicationEventTarget(), pressed, 1, &kind, null_mut(), null_mut());
        let mut state = State {
            settings: Settings::load(),
            changed: Settings::changed(),
            shortcut: String::new(),
            key: null_mut(),
            space: free,
            ticks: 0,
        };
        follow(&mut state);
        STATE.set(Some(state));
        let _timer: *mut AnyObject = msg_send![
            class!(NSTimer),
            scheduledTimerWithTimeInterval: 2.0f64,
            target: &*target,
            selector: sel!(tick:),
            userInfo: null::<AnyObject>(),
            repeats: Bool::YES
        ];
        let _: () = msg_send![app, run];
        drop((item, target));
    });
}
