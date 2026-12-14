use crate::model::ActiveAppInfo;
use crate::platform::{PreferredSystemFonts, ScreenRect, SystemFontCandidate};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent,
    NSFloatingWindowLevel, NSRunningApplication, NSScreen, NSViewLayerContentsPlacement, NSWindow,
    NSWindowCollectionBehavior, NSWindowLevel, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSNull, ns_string};
use objc2_quartz_core::{CAAction, CATransaction, kCAGravityLeft, kCAGravityRight};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;

type CGEventSourceRef = *mut c_void;
type CGEventRef = *mut c_void;
type CGEventSourceStateID = i32;
type CGEventFlags = u64;
type CGKeyCode = u16;

const K_CG_EVENT_SOURCE_STATE_PRIVATE: CGEventSourceStateID = -1;
const K_CG_EVENT_FLAG_MASK_COMMAND: CGEventFlags = 0x0010_0000;
const K_VK_ANSI_V: CGKeyCode = 0x09;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state_id: CGEventSourceStateID) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: CGKeyCode,
        key_down: bool,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    fn CGEventPostToPid(pid: i32, event: CGEventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external_representation: bool,
    ) -> *const c_void;
    fn CFStringGetCString(
        the_string: *const c_void,
        buffer: *mut u8,
        buffer_size: isize,
        encoding: u32,
    ) -> bool;
    fn CFURLCopyFileSystemPath(url: *const c_void, path_style: isize) -> *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontCreateWithName(name: *const c_void, size: f64, matrix: *const c_void)
    -> *const c_void;
    fn CTFontCopyPostScriptName(font: *const c_void) -> *const c_void;
    fn CTFontCopyAttribute(font: *const c_void, attribute: *const c_void) -> *const c_void;
    static kCTFontURLAttribute: *const c_void;
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_URL_POSIX_PATH_STYLE: isize = 0;

struct CfOwned(*mut c_void);

impl Drop for CfOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0.cast()) };
        }
    }
}

pub fn capture_frontmost_app_identity() -> Option<ActiveAppInfo> {
    let self_pid = std::process::id() as i32;
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.frontmostApplication()?;
    let pid = app.processIdentifier();
    if pid == self_pid {
        return None;
    }

    let app_name = app
        .localizedName()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let bundle_id = app
        .bundleIdentifier()
        .map(|s| s.to_string())
        .unwrap_or_else(|| app_name.clone());

    Some(ActiveAppInfo {
        app_name,
        process_or_bundle: bundle_id,
        pid: pid as u64,
        window_rect: None,
        window_handle: None,
    })
}

pub fn capture_frontmost_app() -> Option<ActiveAppInfo> {
    let mut info = capture_frontmost_app_identity()?;
    info.window_rect = active_win_pos_rs::get_position().ok().and_then(|pos| {
        if pos.width > 10.0 && pos.height > 10.0 {
            Some((
                pos.x as f32,
                pos.y as f32,
                pos.width as f32,
                pos.height as f32,
            ))
        } else {
            None
        }
    });
    Some(info)
}

pub fn restore_frontmost_app(app: &ActiveAppInfo) -> bool {
    let pid = app.pid as i32;
    if pid <= 0 {
        return false;
    }
    if let Some(running) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        #[allow(deprecated)]
        let opts = NSApplicationActivationOptions::ActivateIgnoringOtherApps;
        return running.activateWithOptions(opts);
    }
    false
}

/// Uses CoreGraphics CGEvents directly with ANSI `V` (0x09) + `Command` so background
/// paste execution never calls HIToolbox keyboard layout APIs off the main thread.
fn build_paste_command_v_events() -> Result<(CfOwned, CfOwned, CfOwned), String> {
    let source = unsafe { CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_PRIVATE) };
    if source.is_null() {
        return Err("创建 CoreGraphics 事件源失败".to_string());
    }
    let source = CfOwned(source);

    let key_down = unsafe { CGEventCreateKeyboardEvent(source.0, K_VK_ANSI_V, true) };
    if key_down.is_null() {
        return Err("创建 ⌘V 按下事件失败".to_string());
    }
    let key_down = CfOwned(key_down);
    unsafe { CGEventSetFlags(key_down.0, K_CG_EVENT_FLAG_MASK_COMMAND) };

    let key_up = unsafe { CGEventCreateKeyboardEvent(source.0, K_VK_ANSI_V, false) };
    if key_up.is_null() {
        return Err("创建 ⌘V 释放事件失败".to_string());
    }
    let key_up = CfOwned(key_up);
    unsafe { CGEventSetFlags(key_up.0, K_CG_EVENT_FLAG_MASK_COMMAND) };

    Ok((source, key_down, key_up))
}

pub fn simulate_paste(target: &ActiveAppInfo) -> Result<(), String> {
    if !has_accessibility_permission() {
        return Err("需要「辅助功能」权限才能自动粘贴（已复制，请按 ⌘V 粘贴）".to_string());
    }
    let (_source, key_down, key_up) = build_paste_command_v_events()?;
    if !super::is_paste_target(target) {
        return Err("前台窗口已改变".into());
    }
    unsafe {
        CGEventPostToPid(target.pid as i32, key_down.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
        CGEventPostToPid(target.pid as i32, key_up.0);
    }
    Ok(())
}

pub fn has_accessibility_permission() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn prompt_accessibility_permission() -> bool {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let trusted = AXIsProcessTrustedWithOptions(dict);
        if !dict.is_null() {
            CFRelease(dict);
        }
        trusted
    }
}

pub fn open_accessibility_settings() {
    let _ = prompt_accessibility_permission();
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

pub fn configure_macos_accessory_mode() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

pub fn activate_self_window() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

pub fn hide_self_app() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.hide(None);
    }
}

fn screen_bounds_at_cocoa_point(
    mtm: MainThreadMarker,
    pt: objc2_foundation::NSPoint,
) -> ScreenRect {
    let fallback_rect = ScreenRect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };

    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return fallback_rect;
    }

    let primary_height = screens.objectAtIndex(0).frame().size.height;
    let to_screen_rect = |screen: objc2::rc::Retained<NSScreen>| {
        let vis = screen.visibleFrame();
        ScreenRect {
            x: vis.origin.x as f32,
            y: (primary_height - (vis.origin.y + vis.size.height)) as f32,
            width: vis.size.width as f32,
            height: vis.size.height as f32,
        }
    };

    for i in 0..screens.len() {
        let screen = screens.objectAtIndex(i);
        let frame = screen.frame();
        let in_x = pt.x >= frame.origin.x && pt.x <= frame.origin.x + frame.size.width;
        let in_y = pt.y >= frame.origin.y && pt.y <= frame.origin.y + frame.size.height;
        if in_x && in_y {
            return to_screen_rect(screen);
        }
    }

    to_screen_rect(screens.objectAtIndex(0))
}

pub fn get_cursor_and_monitor_bounds(_dpi_scale: f32) -> ((f32, f32), ScreenRect) {
    let fallback_rect = ScreenRect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };

    let mouse = NSEvent::mouseLocation();
    let Some(mtm) = MainThreadMarker::new() else {
        return ((mouse.x as f32, mouse.y as f32), fallback_rect);
    };

    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return ((mouse.x as f32, mouse.y as f32), fallback_rect);
    }

    let primary_height = screens.objectAtIndex(0).frame().size.height;
    let cursor_x = mouse.x as f32;
    let cursor_y = (primary_height - mouse.y) as f32;
    (
        (cursor_x, cursor_y),
        screen_bounds_at_cocoa_point(mtm, mouse),
    )
}

pub fn monitor_bounds_for_point(x: f32, y: f32, _dpi_scale: f32) -> ScreenRect {
    let fallback_rect = ScreenRect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return fallback_rect;
    };
    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return fallback_rect;
    }
    let primary_height = screens.objectAtIndex(0).frame().size.height;
    let pt = objc2_foundation::NSPoint::new(x as f64, primary_height - y as f64);
    screen_bounds_at_cocoa_point(mtm, pt)
}

fn earth_ns_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    app.keyWindow().or_else(|| {
        let windows = app.windows();
        (0..windows.len())
            .map(|i| windows.objectAtIndex(i))
            .find(|w| w.title().to_string() == "Earth")
            .or_else(|| (!windows.is_empty()).then(|| windows.objectAtIndex(0)))
    })
}

pub fn configure_main_window(_cc: &eframe::CreationContext<'_>) {}

pub fn invalidate_window_shadow() {
    if let Some(mtm) = MainThreadMarker::new()
        && let Some(window) = earth_ns_window(mtm)
    {
        window.invalidateShadow();
    }
}

/// Anchors AppKit/Metal layer contents to the right or left edge during OS viewport resizes
/// so collapsing or expanding from the left never squashes or shifts the card rightward.
pub fn set_window_resize_anchor_right(anchor_right: bool) {
    use std::sync::atomic::{AtomicU8, Ordering};
    static LAST_ANCHOR: AtomicU8 = AtomicU8::new(0);
    let desired = if anchor_right { 2 } else { 1 };
    if LAST_ANCHOR.load(Ordering::Relaxed) == desired {
        return;
    }

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window) = earth_ns_window(mtm) else {
        return;
    };
    let Some(view) = window.contentView() else {
        return;
    };
    LAST_ANCHOR.store(desired, Ordering::Relaxed);
    let (placement, gravity) = if anchor_right {
        unsafe { (NSViewLayerContentsPlacement::Right, kCAGravityRight) }
    } else {
        unsafe { (NSViewLayerContentsPlacement::Left, kCAGravityLeft) }
    };

    CATransaction::begin();
    CATransaction::setDisableActions(true);
    view.setLayerContentsPlacement(placement);
    if let Some(root_layer) = view.layer() {
        root_layer.setContentsGravity(gravity);
        root_layer.setMasksToBounds(true);
        if let Some(sublayers) = unsafe { root_layer.sublayers() } {
            let null_action = NSNull::null();
            let action_obj: &ProtocolObject<dyn CAAction> = ProtocolObject::from_ref(&*null_action);
            let keys = [
                ns_string!("bounds"),
                ns_string!("position"),
                ns_string!("contentsGravity"),
            ];
            let vals = [action_obj, action_obj, action_obj];
            let no_actions = NSDictionary::from_slices(&keys, &vals);
            for i in 0..sublayers.len() {
                let sub = sublayers.objectAtIndex(i);
                sub.setContentsGravity(gravity);
                sub.setMasksToBounds(true);
                sub.setActions(Some(&no_actions));
            }
        }
    }
    CATransaction::commit();
}

/// Elevates the Earth NSWindow above normal, floating, and modal windows across Spaces while
/// ensuring it never hides when clicking other applications.
pub fn set_window_pinned(pinned: bool) {
    const UTILITY_WINDOW_LEVEL: NSWindowLevel = 19;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window) = earth_ns_window(mtm) else {
        return;
    };
    window.setHidesOnDeactivate(false);
    if pinned {
        window.setLevel(UTILITY_WINDOW_LEVEL);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.orderFrontRegardless();
    } else {
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace);
    }
}

pub fn reveal_in_file_manager(path: &Path) {
    let _ = Command::new("open").arg("-R").arg(path).spawn();
}

pub fn open_directory(path: &Path) {
    let _ = Command::new("open").arg(path).spawn();
}

pub fn open_url(url: &str) {
    let _ = Command::new("open").arg(url).spawn();
}

fn cf_string_to_rust(cf_str: *const c_void) -> Option<String> {
    if cf_str.is_null() {
        return None;
    }
    let mut buf = vec![0u8; 2048];
    let ok = unsafe {
        CFStringGetCString(
            cf_str,
            buf.as_mut_ptr(),
            buf.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
        )
    };
    if !ok {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8(buf[..end].to_vec()).ok()
}

pub fn resolve_font_path_by_postscript_name(ps_name: &str) -> Option<PathBuf> {
    let cf_name = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            ps_name.as_ptr(),
            ps_name.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            false,
        )
    };
    if cf_name.is_null() {
        return None;
    }
    let _name_guard = CfOwned(cf_name.cast_mut());

    let ct_font = unsafe { CTFontCreateWithName(cf_name, 0.0, std::ptr::null()) };
    if ct_font.is_null() {
        return None;
    }
    let _font_guard = CfOwned(ct_font.cast_mut());

    let actual_ps = unsafe { CTFontCopyPostScriptName(ct_font) };
    if actual_ps.is_null() {
        return None;
    }
    let _ps_guard = CfOwned(actual_ps.cast_mut());
    if cf_string_to_rust(actual_ps).as_deref() != Some(ps_name) {
        return None;
    }

    let url_ref = unsafe { CTFontCopyAttribute(ct_font, kCTFontURLAttribute) };
    if url_ref.is_null() {
        return None;
    }
    let _url_guard = CfOwned(url_ref.cast_mut());

    let path_cf = unsafe { CFURLCopyFileSystemPath(url_ref, K_CF_URL_POSIX_PATH_STYLE) };
    if path_cf.is_null() {
        return None;
    }
    let _path_guard = CfOwned(path_cf.cast_mut());

    let path = PathBuf::from(cf_string_to_rust(path_cf)?);
    path.is_file().then_some(path)
}

pub fn preferred_system_fonts() -> PreferredSystemFonts {
    let mut ui = Vec::new();
    // Always place Apple's native San Francisco UI font first when available: it ships on
    // every macOS version with `glyf` outlines, zero line gap, and complete Latin + macOS
    // shortcut symbol coverage (`⇧⌘⌥⌃⌫⏎⎋✓⚠`), preventing baseline jumps when PingFang is
    // absent or `hvgl`-only on newer macOS releases.
    let sfns_path = PathBuf::from("/System/Library/Fonts/SFNS.ttf");
    if sfns_path.is_file() && crate::ui::theme::font_file_supports_face(&sfns_path, ".SFNS-Regular")
    {
        ui.push(SystemFontCandidate {
            path: sfns_path,
            postscript_name: ".SFNS-Regular",
        });
    }

    for (ps, fallback_path) in [
        ("PingFangSC-Regular", None),
        (
            "HiraginoSansGB-W3",
            Some("/System/Library/Fonts/Hiragino Sans GB.ttc"),
        ),
        (
            "STHeitiSC-Medium",
            Some("/System/Library/Fonts/STHeiti Medium.ttc"),
        ),
        (
            "STHeitiSC-Light",
            Some("/System/Library/Fonts/STHeiti Light.ttc"),
        ),
        (
            "ArialUnicodeMS",
            Some("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
        ),
        ("ArialUnicodeMS", Some("/Library/Fonts/Arial Unicode.ttf")),
    ] {
        let resolved = resolve_font_path_by_postscript_name(ps)
            .filter(|p| crate::ui::theme::font_file_supports_face(p, ps))
            .or_else(|| {
                fallback_path
                    .map(PathBuf::from)
                    .filter(|p| p.is_file() && crate::ui::theme::font_file_supports_face(p, ps))
            });
        if let Some(path) = resolved {
            ui.push(SystemFontCandidate {
                path,
                postscript_name: ps,
            });
            break;
        }
    }

    let mut monospace = Vec::new();
    if let Some(path) = resolve_font_path_by_postscript_name("Menlo-Regular")
        .filter(|p| crate::ui::theme::font_file_supports_face(p, "Menlo-Regular"))
        .or_else(|| {
            Some(PathBuf::from("/System/Library/Fonts/Menlo.ttc")).filter(|p| {
                p.is_file() && crate::ui::theme::font_file_supports_face(p, "Menlo-Regular")
            })
        })
    {
        monospace.push(SystemFontCandidate {
            path,
            postscript_name: "Menlo-Regular",
        });
    }

    PreferredSystemFonts { ui, monospace }
}

pub fn available_system_fonts() -> crate::platform::AvailableSystemFonts {
    use crate::platform::{AvailableSystemFonts, SystemFontOption};

    let probe = |specs: &[(&str, &str, &str, Option<&str>)]| -> Vec<SystemFontOption> {
        let mut out = Vec::new();
        for &(id, label, ps, fallback_path) in specs {
            let resolved = (!ps.starts_with('.'))
                .then(|| resolve_font_path_by_postscript_name(ps))
                .flatten()
                .filter(|p| crate::ui::theme::font_file_supports_face(p, ps))
                .or_else(|| {
                    fallback_path
                        .map(PathBuf::from)
                        .filter(|p| p.is_file() && crate::ui::theme::font_file_supports_face(p, ps))
                });
            if let Some(path) = resolved {
                out.push(SystemFontOption {
                    id: id.to_string(),
                    label: label.to_string(),
                    path,
                    postscript_name: ps.to_string(),
                });
            }
        }
        out
    };

    let ui = probe(&[
        (
            "SFNS",
            "San Francisco (SF Pro)",
            ".SFNS-Regular",
            Some("/System/Library/Fonts/SFNS.ttf"),
        ),
        ("PingFangSC", "PingFang SC", "PingFangSC-Regular", None),
        (
            "HiraginoSansGB",
            "Hiragino Sans GB",
            "HiraginoSansGB-W3",
            Some("/System/Library/Fonts/Hiragino Sans GB.ttc"),
        ),
        (
            "HelveticaNeue",
            "Helvetica Neue",
            "HelveticaNeue",
            Some("/System/Library/Fonts/HelveticaNeue.ttc"),
        ),
        (
            "AvenirNext",
            "Avenir Next",
            "AvenirNext-Regular",
            Some("/System/Library/Fonts/Avenir Next.ttc"),
        ),
        (
            "STHeiti",
            "STHeiti",
            "STHeitiSC-Medium",
            Some("/System/Library/Fonts/STHeiti Medium.ttc"),
        ),
        ("Inter", "Inter", "Inter-Regular", None),
        ("NotoSansSC", "Noto Sans SC", "NotoSansSC-Regular", None),
    ]);

    let monospace = probe(&[
        (
            "Menlo",
            "Menlo",
            "Menlo-Regular",
            Some("/System/Library/Fonts/Menlo.ttc"),
        ),
        (
            "SFMono",
            "SF Mono",
            "SFMono-Regular",
            Some("/System/Library/Fonts/SFNSMono.ttf"),
        ),
        (
            "Monaco",
            "Monaco",
            "Monaco",
            Some("/System/Library/Fonts/Monaco.ttf"),
        ),
        (
            "CourierNew",
            "Courier New",
            "CourierNewPSMT",
            Some("/System/Library/Fonts/Supplemental/Courier New.ttf"),
        ),
        (
            "JetBrainsMono",
            "JetBrains Mono",
            "JetBrainsMono-Regular",
            None,
        ),
        ("FiraCode", "Fira Code", "FiraCode-Regular", None),
        ("Hack", "Hack", "Hack-Regular", None),
        (
            "CascadiaMono",
            "Cascadia Mono",
            "CascadiaMono-Regular",
            None,
        ),
    ]);

    AvailableSystemFonts { ui, monospace }
}

mod drag_out {
    use crate::platform::ExternalDragPayload;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{NSApplication, NSEvent, NSWorkspace};
    use objc2_foundation::{
        NSArray, NSData, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
    };
    use std::cell::RefCell;

    const NS_EVENT_TYPE_LEFT_MOUSE_DOWN: usize = 1;
    const NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED: usize = 6;

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        struct EarthDragSource;

        unsafe impl NSObjectProtocol for EarthDragSource {}

        impl EarthDragSource {
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn source_op_mask(&self, _session: *const AnyObject, _context: isize) -> usize {
                1 // NSDragOperationCopy
            }
        }
    );

    thread_local! {
        static DRAG_SOURCE: RefCell<Option<Retained<EarthDragSource>>> = const { RefCell::new(None) };
    }

    fn shared_drag_source(mtm: MainThreadMarker) -> Retained<EarthDragSource> {
        DRAG_SOURCE.with(|slot| {
            let mut borrow = slot.borrow_mut();
            if let Some(existing) = borrow.as_ref() {
                return existing.clone();
            }
            let allocated = EarthDragSource::alloc(mtm).set_ivars(());
            let source: Retained<EarthDragSource> = unsafe { msg_send![super(allocated), init] };
            *borrow = Some(source.clone());
            source
        })
    }

    pub fn start_external_drag(payload: &ExternalDragPayload) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("系统拖拽须在主线程发起")?;
        let app = NSApplication::sharedApplication(mtm);
        let Some(window) = app.keyWindow().or_else(|| app.mainWindow()) else {
            return Err("未找到活动窗口".into());
        };
        let Some(content_view) = window.contentView() else {
            return Err("窗口缺少内容视图".into());
        };

        // AppKit requires a mouse-down or mouse-dragged NSEvent for beginDraggingSessionWithItems.
        let drag_event: Retained<AnyObject> = if let Some(ev) = app.currentEvent()
            && matches!(
                unsafe {
                    let kind: usize = msg_send![&*ev, type];
                    kind
                },
                NS_EVENT_TYPE_LEFT_MOUSE_DOWN | NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED
            ) {
            unsafe { Retained::cast_unchecked(ev) }
        } else {
            let screen_pt = NSEvent::mouseLocation();
            let screen_rect = NSRect::new(screen_pt, NSSize::new(0.0, 0.0));
            let win_rect: NSRect =
                unsafe { msg_send![&*window, convertRectFromScreen: screen_rect] };
            let win_num: isize = unsafe { msg_send![&*window, windowNumber] };
            let event_cls = AnyClass::get(c"NSEvent").ok_or("无法加载 NSEvent")?;
            let synth: Option<Retained<AnyObject>> = unsafe {
                msg_send![
                    event_cls,
                    mouseEventWithType: NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED,
                    location: win_rect.origin,
                    modifierFlags: 0usize,
                    timestamp: 0.0f64,
                    windowNumber: win_num,
                    context: std::ptr::null::<AnyObject>(),
                    eventNumber: 0isize,
                    clickCount: 1isize,
                    pressure: 1.0f32
                ]
            };
            synth.ok_or("未获取到当前鼠标拖拽事件")?
        };

        let dragging_item_cls =
            AnyClass::get(c"NSDraggingItem").ok_or("无法加载 NSDraggingItem")?;
        let pb_item_cls = AnyClass::get(c"NSPasteboardItem").ok_or("无法加载 NSPasteboardItem")?;
        let ns_image_cls = AnyClass::get(c"NSImage").ok_or("无法加载 NSImage")?;

        let win_pt: NSPoint = unsafe { msg_send![&*drag_event, locationInWindow] };
        let view_pt: NSPoint = unsafe {
            msg_send![
                &*content_view,
                convertPoint: win_pt,
                fromView: std::ptr::null::<AnyObject>()
            ]
        };
        let default_frame = NSRect::new(
            NSPoint::new(view_pt.x - 16.0, view_pt.y - 16.0),
            NSSize::new(32.0, 32.0),
        );

        let make_blank_image = || -> Retained<AnyObject> {
            unsafe {
                let raw: Allocated<AnyObject> = msg_send![ns_image_cls, alloc];
                msg_send![raw, initWithSize: NSSize::new(32.0, 32.0)]
            }
        };

        let mut drag_items: Vec<Retained<AnyObject>> = Vec::new();
        match payload {
            ExternalDragPayload::Text(text) => {
                if text.is_empty() {
                    return Err("没有可拖出的文本内容".into());
                }
                let pb_item: Retained<AnyObject> = unsafe { msg_send![pb_item_cls, new] };
                let ns_text = NSString::from_str(text);
                let uti = NSString::from_str("public.utf8-plain-text");
                let _: bool = unsafe { msg_send![&*pb_item, setString: &*ns_text, forType: &*uti] };
                let drag_item: Retained<AnyObject> = unsafe {
                    let raw: Allocated<AnyObject> = msg_send![dragging_item_cls, alloc];
                    msg_send![raw, initWithPasteboardWriter: &*pb_item]
                };
                let img = make_blank_image();
                let _: () = unsafe {
                    msg_send![&*drag_item, setDraggingFrame: default_frame, contents: &*img]
                };
                drag_items.push(drag_item);
            }
            ExternalDragPayload::Files(paths) => {
                let workspace = NSWorkspace::sharedWorkspace();
                for path in paths {
                    let ns_path = NSString::from_str(&path.to_string_lossy());
                    let url = NSURL::fileURLWithPath(&ns_path);
                    let drag_item: Retained<AnyObject> = unsafe {
                        let raw: Allocated<AnyObject> = msg_send![dragging_item_cls, alloc];
                        msg_send![raw, initWithPasteboardWriter: &*url]
                    };
                    let icon: Option<Retained<AnyObject>> =
                        unsafe { msg_send![&*workspace, iconForFile: &*ns_path] };
                    let img = icon.unwrap_or_else(make_blank_image);
                    let _: () = unsafe {
                        msg_send![&*drag_item, setDraggingFrame: default_frame, contents: &*img]
                    };
                    drag_items.push(drag_item);
                }
            }
            ExternalDragPayload::ImageFiles(paths) => {
                let file_url_uti = NSString::from_str("public.file-url");
                let png_uti = NSString::from_str("public.png");
                for path in paths {
                    let ns_path = NSString::from_str(&path.to_string_lossy());
                    let url = NSURL::fileURLWithPath(&ns_path);
                    let pb_item: Retained<AnyObject> = unsafe { msg_send![pb_item_cls, new] };
                    if let Some(abs) = url.absoluteString() {
                        let _: bool = unsafe {
                            msg_send![&*pb_item, setString: &*abs, forType: &*file_url_uti]
                        };
                    }
                    if let Ok(bytes) = std::fs::read(path) {
                        let data = NSData::with_bytes(&bytes);
                        let _: bool =
                            unsafe { msg_send![&*pb_item, setData: &*data, forType: &*png_uti] };
                    }
                    let drag_item: Retained<AnyObject> = unsafe {
                        let raw: Allocated<AnyObject> = msg_send![dragging_item_cls, alloc];
                        msg_send![raw, initWithPasteboardWriter: &*pb_item]
                    };
                    let img: Option<Retained<AnyObject>> = unsafe {
                        let raw: Allocated<AnyObject> = msg_send![ns_image_cls, alloc];
                        msg_send![raw, initWithContentsOfFile: &*ns_path]
                    };
                    let img = img.unwrap_or_else(make_blank_image);
                    let frame = NSRect::new(
                        NSPoint::new(view_pt.x - 24.0, view_pt.y - 24.0),
                        NSSize::new(48.0, 48.0),
                    );
                    let _: () =
                        unsafe { msg_send![&*drag_item, setDraggingFrame: frame, contents: &*img] };
                    drag_items.push(drag_item);
                }
            }
        }

        if drag_items.is_empty() {
            return Err("没有可拖出的有效条目".into());
        }

        let refs: Vec<&AnyObject> = drag_items.iter().map(|it| &**it).collect();
        let ns_array = NSArray::from_slice(&refs);
        let source = shared_drag_source(mtm);
        let source_obj: &AnyObject = &source;
        let session: *mut AnyObject = unsafe {
            msg_send![
                &*content_view,
                beginDraggingSessionWithItems: &*ns_array,
                event: &*drag_event,
                source: source_obj
            ]
        };
        if session.is_null() {
            return Err("系统未能启动拖拽会话".into());
        }
        Ok(())
    }
}

pub fn start_external_drag(payload: &crate::platform::ExternalDragPayload) -> Result<(), String> {
    drag_out::start_external_drag(payload)
}

pub fn autostart_entry_needs_refresh(expected_app_path: &str, autostart_arg: &str) -> bool {
    let Some(base_dirs) = directories::BaseDirs::new() else {
        return false;
    };
    let plist_path = base_dirs
        .home_dir()
        .join("Library/LaunchAgents/Earth.plist");
    let Ok(contents) = std::fs::read_to_string(&plist_path) else {
        return false;
    };
    !contents.contains(expected_app_path) || !contents.contains(autostart_arg)
}

pub fn install_shortcut_repaint_ctx(_ctx: &egui::Context) {}

pub fn system_is_dark() -> Option<bool> {
    let mtm = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(mtm);
    let appearance: Option<Retained<objc2::runtime::AnyObject>> =
        unsafe { objc2::msg_send![&app, effectiveAppearance] };
    let appearance = appearance?;
    let name: Option<Retained<objc2_foundation::NSString>> =
        unsafe { objc2::msg_send![&appearance, name] };
    let name = name?.to_string();
    Some(name.contains("Dark"))
}

mod theme_observer {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_foundation::{NSObject, NSObjectProtocol, ns_string};
    use std::cell::RefCell;
    use std::time::Duration;

    pub struct ThemeObserverState {
        ctx: egui::Context,
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = ThemeObserverState]
        pub struct ThemeChangeObserver;

        unsafe impl NSObjectProtocol for ThemeChangeObserver {}

        impl ThemeChangeObserver {
            #[unsafe(method(systemThemeChanged:))]
            fn system_theme_changed(&self, _notification: Option<&AnyObject>) {
                self.ivars().ctx.request_repaint();
                self.ivars()
                    .ctx
                    .request_repaint_after(Duration::from_millis(120));
            }
        }
    );

    thread_local! {
        static OBSERVER: RefCell<Option<Retained<ThemeChangeObserver>>> = const { RefCell::new(None) };
    }

    pub fn install(ctx: &egui::Context) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        OBSERVER.with(|slot| {
            if slot.borrow().is_some() {
                return;
            }
            let Some(center_cls) = AnyClass::get(c"NSDistributedNotificationCenter") else {
                return;
            };
            let center: Option<Retained<AnyObject>> =
                unsafe { msg_send![center_cls, defaultCenter] };
            let Some(center) = center else {
                return;
            };
            let observer =
                ThemeChangeObserver::alloc(mtm).set_ivars(ThemeObserverState { ctx: ctx.clone() });
            let observer: Retained<ThemeChangeObserver> =
                unsafe { msg_send![super(observer), init] };
            let target: &AnyObject = &observer;
            let notif_name = ns_string!("AppleInterfaceThemeChangedNotification");
            let nil_obj: *const AnyObject = std::ptr::null();
            let _: () = unsafe {
                msg_send![
                    &*center,
                    addObserver: target,
                    selector: sel!(systemThemeChanged:),
                    name: notif_name,
                    object: nil_obj
                ]
            };
            *slot.borrow_mut() = Some(observer);
        });
    }
}

pub fn install_system_theme_observer(ctx: &egui::Context) {
    theme_observer::install(ctx);
}

pub fn set_shortcut_recording(_active: bool, _allow_super: bool) {}

pub fn poll_native_shortcut_event() -> Option<crate::platform::NativeShortcutEvent> {
    None
}

pub fn native_recording_modifiers() -> Option<(bool, bool, bool, bool)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_cgevent_builds_safely_off_main_thread() {
        std::thread::spawn(|| {
            let (source, down, up) = build_paste_command_v_events()
                .expect("CoreGraphics paste events should build on background thread");
            assert!(!source.0.is_null());
            assert!(!down.0.is_null());
            assert!(!up.0.is_null());
        })
        .join()
        .expect("worker thread panicked while building paste events");
    }

    #[test]
    fn resolves_pingfang_and_menlo_via_coretext() {
        let fonts = preferred_system_fonts();
        assert!(!fonts.ui.is_empty(), "expected macOS UI font candidate");
        assert!(fonts.ui[0].path.is_file());
        assert!(
            !fonts.monospace.is_empty(),
            "expected macOS Menlo font candidate"
        );
        assert!(fonts.monospace[0].path.is_file());
    }
}
