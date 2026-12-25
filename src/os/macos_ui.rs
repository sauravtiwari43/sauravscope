//! Parts of the Mac's interface that no crate here covers: glass, dragging
//! files out, Get Info, small pictures, and starting at login.

use super::{home, protected, run_open};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, class, define_class, msg_send};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// Where files are kept that can be made again.
pub fn cache_dir() -> Option<PathBuf> {
    Some(home()?.join("Library/Caches/SauravScope"))
}

/// Opens a page of the project in the browser.
pub fn open_page(url: &'static str) {
    run_open(&[url], |_| {});
}

/// Opens Terminal in a folder.
pub fn terminal(folder: &str) -> Result<(), String> {
    run_open(&["-a", "Terminal", folder], |_| {});
    Ok(())
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSPerformService(name: *const NSString, board: *mut AnyObject) -> Bool;
}

/// Shows Finder's Get Info window.
pub fn properties(path: &str) -> Result<(), String> {
    let ok = autoreleasepool(|_| unsafe {
        let board: Retained<AnyObject> = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
        let kind = NSString::from_str("NSStringPboardType");
        let kinds: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*kind];
        let _: isize = msg_send![&*board, declareTypes: &*kinds, owner: null::<AnyObject>()];
        let _: Bool = msg_send![&*board, setString: &*NSString::from_str(path), forType: &*kind];
        let service = NSString::from_str("Finder/Show Info");
        NSPerformService(&*service, Retained::as_ptr(&board).cast_mut()).as_bool()
    });
    if ok { Ok(()) } else { Err("Finder could not show the information.".into()) }
}

fn view_of(window: RawWindowHandle) -> Option<*mut AnyObject> {
    let RawWindowHandle::AppKit(h) = window else { return None };
    Some(h.ns_view.as_ptr().cast())
}

static DRAGGING: AtomicBool = AtomicBool::new(false);

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "SauravScopeDragSource"]
    struct DragSource;

    impl DragSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn allowed(&self, _session: &AnyObject, _context: isize) -> usize {
            // Copy or link. Never move, so a slip of the hand changes nothing.
            3
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &AnyObject, _at: NSPoint, _operation: usize) {
            DRAGGING.store(false, Relaxed);
        }
    }
);

static ASKED: Mutex<Option<String>> = Mutex::new(None);
static WHEN_ASKED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "SauravScopeService"]
    struct Service;

    impl Service {
        #[unsafe(method(scanFolder:userData:error:))]
        fn scan_folder(&self, board: &AnyObject, _data: *mut AnyObject, _error: *mut *mut AnyObject) {
            let path = unsafe {
                let url: *mut NSURL = msg_send![class!(NSURL), URLFromPasteboard: board];
                url.as_ref().and_then(|u| u.path()).map(|p| p.to_string())
            };
            if let Some(path) = path {
                *ASKED.lock().unwrap() = Some(path);
                if let Some(tell) = WHEN_ASKED.get() {
                    tell();
                }
            }
        }
    }
);

/// Answers "Scan with SauravScope" in Finder's Services menu. `tell` is called
/// when a folder is waiting in [`asked_folder`].
pub fn answer_service(tell: impl Fn() + Send + Sync + 'static) {
    if WHEN_ASKED.set(Box::new(tell)).is_err() {
        return;
    }
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let service: Retained<Service> = msg_send![Service::alloc(), init];
        let _: () = msg_send![app, setServicesProvider: &*service];
        // The app does not keep it alive itself.
        std::mem::forget(service);
    }
}

/// The folder Finder asked to scan, once.
pub fn asked_folder() -> Option<String> {
    ASKED.lock().unwrap().take()
}

thread_local! {
    static SOURCE: RefCell<Option<Retained<DragSource>>> = const { RefCell::new(None) };
    static GLASS: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// Whether something dragged out of this app is still in the air.
pub fn dragging() -> bool {
    DRAGGING.load(Relaxed)
}

/// Lets the person drop an item in another app. They always get a copy.
pub fn drag(window: RawWindowHandle, path: &str) -> Result<(), String> {
    let Some(view) = view_of(window) else { return Ok(()) };
    autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let event: *mut AnyObject = msg_send![app, currentEvent];
        if event.is_null() {
            return;
        }
        // Only mouse events can start a drag: left button down (1) or moved with
        // the button held (6).
        let kind: usize = msg_send![event, type];
        if kind != 1 && kind != 6 {
            return;
        }
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let item: *mut AnyObject = msg_send![class!(NSDraggingItem), alloc];
        let item: *mut AnyObject = msg_send![item, initWithPasteboardWriter: &*url];
        let Some(item) = Retained::from_raw(item) else { return };
        let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let icon: *mut AnyObject = msg_send![space, iconForFile: &*NSString::from_str(path)];
        let at: NSPoint = msg_send![event, locationInWindow];
        let at: NSPoint = msg_send![view, convertPoint: at, fromView: null::<AnyObject>()];
        let frame = NSRect::new(NSPoint::new(at.x - 24.0, at.y - 24.0), NSSize::new(48.0, 48.0));
        let _: () = msg_send![&*item, setDraggingFrame: frame, contents: icon];
        let items: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*item];
        let source: Retained<DragSource> = msg_send![DragSource::alloc(), init];
        DRAGGING.store(true, Relaxed);
        let _: *mut AnyObject = msg_send![view, beginDraggingSessionWithItems: &*items, event: event, source: &*source];
        SOURCE.set(Some(source));
    });
    Ok(())
}

/// Shows a blurred view of what is behind the window, wherever the app leaves it
/// see-through. False if the person asked the system for less transparency.
pub fn glass(window: RawWindowHandle, on: bool) -> bool {
    let Some(view) = view_of(window) else { return false };
    autoreleasepool(|_| unsafe {
        let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let less: Bool = msg_send![space, accessibilityDisplayShouldReduceTransparency];
        let on = on && !less.as_bool();
        GLASS.with_borrow_mut(|glass| {
            if !on {
                if let Some(g) = glass.take() {
                    let _: () = msg_send![&*g, removeFromSuperview];
                }
                return false;
            }
            if glass.is_some() {
                return true;
            }
            let holder: *mut AnyObject = msg_send![view, superview];
            let Some(class) = AnyClass::get(c"NSVisualEffectView") else { return false };
            if holder.is_null() {
                return false;
            }
            let frame: NSRect = msg_send![view, frame];
            let g: *mut AnyObject = msg_send![class, alloc];
            let g: *mut AnyObject = msg_send![g, initWithFrame: frame];
            let Some(g) = Retained::from_raw(g) else { return false };
            // Resizes with the window; the material behind windows; blends with
            // what is behind; looks inactive together with the window.
            let _: () = msg_send![&*g, setAutoresizingMask: 18usize];
            let _: () = msg_send![&*g, setMaterial: 21isize];
            let _: () = msg_send![&*g, setBlendingMode: 0isize];
            let _: () = msg_send![&*g, setState: 0isize];
            let _: () = msg_send![holder, addSubview: &*g, positioned: -1isize, relativeTo: view];
            *glass = Some(g);
            true
        })
    })
}

/// Windows without a title bar keep square corners here.
pub fn round_corners(_: RawWindowHandle) {}

/// Keeps this copy of the app out of the Dock.
pub fn stay_out_of_dock() {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: Bool = msg_send![app, setActivationPolicy: 1isize];
    }
}

// ---- small pictures ----

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(r: Ref);
    fn CFURLCreateFromFileSystemRepresentation(a: Ref, path: *const u8, len: isize, dir: u8) -> Ref;
    fn CFNumberCreate(a: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFDictionaryCreate(
        a: Ref,
        keys: *const Ref,
        values: *const Ref,
        n: isize,
        key_calls: *const c_void,
        value_calls: *const c_void,
    ) -> Ref;
}
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
    static kCGImageSourceCreateThumbnailWithTransform: Ref;
    static kCGImageSourceThumbnailMaxPixelSize: Ref;
    fn CGImageSourceCreateWithURL(url: Ref, options: Ref) -> Ref;
    fn CGImageSourceCreateThumbnailAtIndex(source: Ref, i: usize, options: Ref) -> Ref;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(i: Ref) -> usize;
    fn CGImageGetHeight(i: Ref) -> usize;
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGBitmapContextCreate(data: *mut u8, w: usize, h: usize, bits: usize, row: usize, space: Ref, info: u32) -> Ref;
    fn CGContextDrawImage(c: Ref, rect: NSRect, image: Ref);
}

/// Releases a Core Foundation object at the end of its scope.
struct Own(Ref);
impl Own {
    fn new(r: Ref) -> Option<Own> {
        // Not `then_some`: that would make, and so release, an empty one.
        (!r.is_null()).then(|| Own(r))
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

/// A small picture of an image file: width, height, and premultiplied RGBA.
/// Call it off the UI thread.
pub fn picture(path: &str, side: u32) -> Option<(usize, usize, Vec<u8>)> {
    unsafe {
        let url = Own::new(CFURLCreateFromFileSystemRepresentation(null(), path.as_ptr(), path.len() as isize, 0))?;
        let source = Own::new(CGImageSourceCreateWithURL(url.0, null()))?;
        let side = side as i32;
        // 3 is a 32-bit whole number.
        let side = Own::new(CFNumberCreate(null(), 3, (&raw const side).cast()))?;
        let keys = [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
        ];
        let values = [kCFBooleanTrue, kCFBooleanTrue, side.0];
        let options = Own::new(CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            3,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        ))?;
        let image = Own::new(CGImageSourceCreateThumbnailAtIndex(source.0, 0, options.0))?;
        let (w, h) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut px = vec![0u8; w * h * 4];
        let space = Own::new(CGColorSpaceCreateDeviceRGB())?;
        // 1 is alpha last, already multiplied in.
        let context = Own::new(CGBitmapContextCreate(px.as_mut_ptr(), w, h, 8, w * 4, space.0, 1))?;
        CGContextDrawImage(context.0, NSRect::new(NSPoint::ZERO, NSSize::new(w as f64, h as f64)), image.0);
        drop(context);
        Some((w, h, px))
    }
}

/// Nothing to prepare here.
pub fn picture_thread() {}

// ---- deleting for good ----

/// Deletes one item for good.
pub fn erase(path: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || done(erase_now(&path)));
}

fn erase_now(path: &str) -> Result<(), String> {
    if let Some(why) = protected(path) {
        return Err(why.into());
    }
    let about = std::fs::symlink_metadata(path).map_err(|_| "It is no longer there.".to_owned())?;
    let r = if about.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    r.map_err(|e| super::error_text(e.raw_os_error().unwrap_or(0) as u32))
}

// ---- starting at login ----

const AGENT: &str = "com.sauravtiwari.sauravscope";

fn agent_file() -> Option<PathBuf> {
    Some(home()?.join(format!("Library/LaunchAgents/{AGENT}.plist")))
}

/// Whether the app starts quietly when the person logs in.
pub fn autostart() -> bool {
    agent_file().is_some_and(|f| f.exists())
}

pub fn set_autostart(on: bool) -> bool {
    let (Some(file), Ok(exe)) = (agent_file(), std::env::current_exe()) else { return false };
    if !on {
        return std::fs::remove_file(file).is_ok();
    }
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key><string>{AGENT}</string>
	<key>ProgramArguments</key><array><string>{exe}</string><string>--background</string></array>
	<key>RunAtLoad</key><true/>
	<key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    );
    std::fs::create_dir_all(file.parent().unwrap()).is_ok() && std::fs::write(file, text).is_ok()
}

/// Points the login item at this copy of the app, if it was moved.
pub fn refresh_integration() {
    let text = agent_file().and_then(|f| std::fs::read_to_string(f).ok());
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().replace('&', "&amp;");
    if text.is_some_and(|t| !t.contains(&*exe)) {
        set_autostart(true);
    }
}

pub fn forget_integration() {
    set_autostart(false);
}

// ---- one copy at a time ----

/// Makes sure only one process holds `name`. Returns the id of the process that
/// already does, if there is one.
pub fn claim(name: &str) -> Result<(), i32> {
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::fd::AsRawFd;
    let Some(dir) = cache_dir() else { return Ok(()) };
    let _ = std::fs::create_dir_all(&dir);
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(name));
    let Ok(mut f) = file else { return Ok(()) };
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let mut text = String::new();
        let _ = f.read_to_string(&mut text);
        return Err(text.trim().parse().unwrap_or(0));
    }
    let _ = f.set_len(0);
    let _ = f.seek(SeekFrom::Start(0));
    let _ = write!(f, "{}", std::process::id());
    // Held until the process ends.
    std::mem::forget(f);
    Ok(())
}

/// Ends the process that holds `name`, if there is one.
pub fn end(name: &str) -> bool {
    match claim(name) {
        Err(id) if id > 1 => unsafe { libc::kill(id, libc::SIGTERM) == 0 },
        _ => false,
    }
}

/// Shows a notification. The words are passed as data, never as script.
pub fn notify(title: &str, text: &str) {
    let script = "on run a\ndisplay notification (item 2 of a) with title (item 1 of a)\nend run";
    let _ = Command::new("/usr/bin/osascript").args(["-e", script, "--", title, text]).status();
}
