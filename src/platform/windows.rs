use super::positioning::{self, PopupGeometry};
use crate::model::{ActiveAppInfo, PopupPosition};
use crate::platform::{PreferredSystemFonts, ScreenRect, SystemFontCandidate, TrayPosition};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, SetForegroundWindow,
};

pub fn capture_frontmost_app_identity() -> Option<ActiveAppInfo> {
    capture_frontmost_app()
}

pub fn capture_frontmost_app() -> Option<ActiveAppInfo> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }

        let mut exe_name = String::new();
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !handle.is_null() {
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) != 0 {
                let full_path = String::from_utf16_lossy(&buf[..size as usize]);
                exe_name = Path::new(&full_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&full_path)
                    .to_string();
            }
            CloseHandle(handle);
        }

        let app_name = exe_name
            .strip_suffix(".exe")
            .unwrap_or(&exe_name)
            .to_string();

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // GetWindowRect, GetCursorPos and tray-icon positions share the physical
        // desktop coordinate space in this per-monitor-DPI-aware process.
        let window_rect = if GetWindowRect(hwnd, &mut rect) != 0 {
            let w = (rect.right - rect.left) as f32;
            let h = (rect.bottom - rect.top) as f32;
            if w > 10.0 && h > 10.0 {
                Some((rect.left as f32, rect.top as f32, w, h))
            } else {
                None
            }
        } else {
            None
        };

        Some(ActiveAppInfo {
            app_name,
            process_or_bundle: exe_name,
            pid: pid as u64,
            window_rect,
            window_handle: Some(hwnd as isize),
        })
    }
}

pub fn restore_frontmost_app(app: &ActiveAppInfo) -> bool {
    let Some(raw) = app.window_handle else {
        return false;
    };
    let hwnd = raw as HWND;
    if hwnd.is_null() {
        return false;
    }
    unsafe { SetForegroundWindow(hwnd) != 0 }
}

pub fn simulate_paste(target: &ActiveAppInfo) -> Result<(), String> {
    let mut enigo =
        Enigo::new(&Settings::default()).map_err(|e| format!("初始化输入模拟失败: {e}"))?;
    if !super::is_paste_target(target) {
        return Err("前台窗口已改变".into());
    }
    enigo
        .key(Key::Control, Direction::Press)
        .map_err(|e| format!("模拟 Ctrl 按下失败: {e}"))?;
    let click = enigo.key(Key::V, Direction::Click);
    enigo
        .key(Key::Control, Direction::Release)
        .map_err(|e| format!("模拟 Ctrl 释放失败: {e}"))?;
    click.map_err(|e| format!("模拟 V 键失败: {e}"))
}

pub fn has_accessibility_permission() -> bool {
    true
}

pub fn open_accessibility_settings() {}

pub fn configure_macos_accessory_mode() {}

pub fn activate_self_window() {}

pub fn hide_self_app() {}

fn monitor_dpi_scale(monitor: HMONITOR) -> f32 {
    let mut dpi_x = 0;
    let mut dpi_y = 0;
    // This is also how winit obtains MonitorHandle::scale_factor on Windows.
    if !monitor.is_null()
        && unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } == 0
        && dpi_x > 0
    {
        dpi_x as f32 / 96.0
    } else {
        1.0
    }
}

fn monitor_at_physical_point(pt: POINT) -> (ScreenRect, f32) {
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            dwFlags: 0,
        };
        if !hmon.is_null() {
            GetMonitorInfoW(hmon, &mut info);
        }
        let work = info.rcWork;
        (
            ScreenRect {
                x: work.left as f32,
                y: work.top as f32,
                width: (work.right - work.left) as f32,
                height: (work.bottom - work.top) as f32,
            },
            monitor_dpi_scale(hmon),
        )
    }
}

fn physical_cursor() -> POINT {
    let mut point = POINT { x: 0, y: 0 };
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    point
}

fn bounds_in_viewport(bounds: ScreenRect, current_pixels_per_point: f32) -> ScreenRect {
    let scale = positioning::valid_scale(current_pixels_per_point);
    ScreenRect {
        x: bounds.x / scale,
        y: bounds.y / scale,
        width: bounds.width / scale,
        height: bounds.height / scale,
    }
}

pub fn monitor_bounds_for_point(x: f32, y: f32, dpi_scale: f32) -> ScreenRect {
    let scale = positioning::valid_scale(dpi_scale);
    let pt = POINT {
        x: (x * scale).round() as i32,
        y: (y * scale).round() as i32,
    };
    bounds_in_viewport(monitor_at_physical_point(pt).0, scale)
}

pub fn compute_popup_origin(
    mode: PopupPosition,
    window_size: (f32, f32),
    previous_app: Option<&ActiveAppInfo>,
    tray_position: Option<TrayPosition>,
    current_pixels_per_point: f32,
    zoom_factor: f32,
) -> (f32, f32) {
    let point = physical_cursor();
    let cursor = (point.x as f32, point.y as f32);
    let previous_window = previous_app.and_then(|app| app.window_rect);
    let anchor = positioning::anchor_point(
        mode,
        cursor,
        previous_window,
        tray_position.map(|position| position.monitor_anchor),
    );
    let (monitor, native_scale) = monitor_at_physical_point(POINT {
        x: anchor.0.round() as i32,
        y: anchor.1.round() as i32,
    });
    let physical = positioning::popup_origin(
        mode,
        window_size,
        PopupGeometry {
            cursor,
            monitor,
            previous_window,
            tray_position: tray_position.map(|position| position.popup_anchor),
            target_scale: native_scale * positioning::valid_scale(zoom_factor),
        },
        true,
    );
    positioning::physical_to_viewport(physical, current_pixels_per_point)
}

pub fn configure_main_window(cc: &eframe::CreationContext<'_>) {
    if let Some(window) = cc.winit_window() {
        use winit::platform::windows::{CornerPreference, WindowExtWindows as _};
        // `egui-winit` enables undecorated drop shadows whenever `decorations` is false, which
        // adds a 1px dark top border and a rectangular DWM frame shadow outside our 18px rounded
        // corners and around empty space during workbench animations.
        window.set_undecorated_shadow(false);
        window.set_corner_preference(CornerPreference::DoNotRound);
    }
}

pub fn invalidate_window_shadow() {}

pub fn set_window_resize_anchor_right(_anchor_right: bool) {}

pub fn set_window_pinned(_pinned: bool) {}

pub fn reveal_in_file_manager(path: &Path) {
    let arg = format!("/select,{}", path.display());
    let _ = Command::new("explorer.exe").arg(arg).spawn();
}

pub fn open_directory(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

pub fn open_url(url: &str) {
    let target: Vec<u16> = url.encode_utf16().chain([0]).collect();
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            [111u16, 112, 101, 110, 0].as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

pub fn preferred_system_fonts() -> PreferredSystemFonts {
    let windir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let fonts_dir = windir.join("Fonts");

    let mut ui = Vec::new();
    for (file, ps) in [("segoeui.ttf", "SegoeUI"), ("msyh.ttc", "MicrosoftYaHei")] {
        let p = fonts_dir.join(file);
        if p.is_file() {
            ui.push(SystemFontCandidate {
                path: p,
                postscript_name: ps,
            });
        }
    }

    let mut monospace = Vec::new();
    let consolas = fonts_dir.join("consola.ttf");
    if consolas.is_file() {
        monospace.push(SystemFontCandidate {
            path: consolas,
            postscript_name: "Consolas",
        });
    }

    PreferredSystemFonts { ui, monospace }
}

pub fn available_system_fonts() -> crate::platform::AvailableSystemFonts {
    use crate::platform::{AvailableSystemFonts, SystemFontOption};

    let windir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut dirs = vec![windir.join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join(r"Microsoft\Windows\Fonts"));
    }

    let probe = |specs: &[(&str, &str, &str, &str)]| -> Vec<SystemFontOption> {
        let mut out = Vec::new();
        for &(id, label, file, ps) in specs {
            if let Some(path) = dirs
                .iter()
                .map(|d| d.join(file))
                .find(|p| p.is_file() && crate::ui::theme::font_file_supports_face(p, ps))
            {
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
        ("SegoeUI", "Segoe UI", "segoeui.ttf", "SegoeUI"),
        (
            "MicrosoftYaHei",
            "Microsoft YaHei",
            "msyh.ttc",
            "MicrosoftYaHei",
        ),
        ("DengXian", "DengXian", "Deng.ttf", "DengXian"),
        ("SimSun", "SimSun", "simsun.ttc", "SimSun"),
        ("Arial", "Arial", "arial.ttf", "ArialMT"),
        ("Inter", "Inter", "Inter-Regular.ttf", "Inter-Regular"),
        (
            "NotoSansSC",
            "Noto Sans SC",
            "NotoSansSC-Regular.ttf",
            "NotoSansSC-Regular",
        ),
    ]);

    let monospace = probe(&[
        ("Consolas", "Consolas", "consola.ttf", "Consolas"),
        (
            "CascadiaMono",
            "Cascadia Mono",
            "CascadiaMono.ttf",
            "CascadiaMono-Regular",
        ),
        (
            "CascadiaCode",
            "Cascadia Code",
            "CascadiaCode.ttf",
            "CascadiaCode-Regular",
        ),
        ("CourierNew", "Courier New", "cour.ttf", "CourierNewPSMT"),
        (
            "JetBrainsMono",
            "JetBrains Mono",
            "JetBrainsMono-Regular.ttf",
            "JetBrainsMono-Regular",
        ),
        (
            "FiraCode",
            "Fira Code",
            "FiraCode-Regular.ttf",
            "FiraCode-Regular",
        ),
    ]);

    AvailableSystemFonts { ui, monospace }
}

mod drag_out {
    use crate::platform::ExternalDragPayload;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };

    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
    const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
    const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
    const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
    const DV_E_FORMATETC: i32 = 0x8004_0064u32 as i32;
    const OLE_E_ADVISENOTSUPPORTED: i32 = 0x8004_0003u32 as i32;
    const DRAGDROP_S_DROP: i32 = 0x0004_0100;
    const DRAGDROP_S_CANCEL: i32 = 0x0004_0101;
    const DRAGDROP_S_USEDEFAULTCURSORS: i32 = 0x0004_0102;
    const DROPEFFECT_COPY: u32 = 1;
    const MK_LBUTTON: u32 = 0x0001;
    const CF_UNICODETEXT: u16 = 13;
    const CF_HDROP: u16 = 15;
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IUNKNOWN: Guid = Guid {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDROPSOURCE: Guid = Guid {
        data1: 0x0000_0121,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDATAOBJECT: Guid = Guid {
        data1: 0x0000_010E,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IENUMFORMATETC: Guid = Guid {
        data1: 0x0000_0103,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[allow(dead_code)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FormatEtc {
        cf_format: u16,
        ptd: *mut c_void,
        dw_aspect: u32,
        lindex: i32,
        tymed: u32,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct StgMedium {
        tymed: u32,
        hglobal: *mut c_void,
        punk_for_release: *mut c_void,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct DropFilesHeader {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn OleInitialize(pv_reserved: *const c_void) -> i32;
        fn OleUninitialize();
        fn DoDragDrop(
            data_obj: *mut c_void,
            drop_source: *mut c_void,
            ok_effects: u32,
            effect: *mut u32,
        ) -> i32;
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct DropSourceVtbl {
        query_interface:
            unsafe extern "system" fn(*mut DropSource, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut DropSource) -> u32,
        release: unsafe extern "system" fn(*mut DropSource) -> u32,
        query_continue_drag: unsafe extern "system" fn(*mut DropSource, i32, u32) -> i32,
        give_feedback: unsafe extern "system" fn(*mut DropSource, u32) -> i32,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct DropSource {
        vtbl: *const DropSourceVtbl,
        refs: AtomicU32,
    }

    unsafe extern "system" fn ds_qi(
        this: *mut DropSource,
        riid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() || riid.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IDROPSOURCE {
            unsafe {
                (*this).refs.fetch_add(1, Ordering::Relaxed);
                *out = this.cast();
            }
            S_OK
        } else {
            unsafe { *out = null_mut() };
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn ds_add_ref(this: *mut DropSource) -> u32 {
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }
    unsafe extern "system" fn ds_release(this: *mut DropSource) -> u32 {
        let prev = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) };
        if prev == 1 {
            drop(unsafe { Box::from_raw(this) });
        }
        prev - 1
    }
    unsafe extern "system" fn ds_query_continue(
        _this: *mut DropSource,
        escape_pressed: i32,
        key_state: u32,
    ) -> i32 {
        if escape_pressed != 0 {
            DRAGDROP_S_CANCEL
        } else if (key_state & MK_LBUTTON) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    unsafe extern "system" fn ds_give_feedback(_this: *mut DropSource, _effect: u32) -> i32 {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
        query_interface: ds_qi,
        add_ref: ds_add_ref,
        release: ds_release,
        query_continue_drag: ds_query_continue,
        give_feedback: ds_give_feedback,
    };

    #[allow(dead_code)]
    #[repr(C)]
    struct EnumFormatEtcVtbl {
        query_interface:
            unsafe extern "system" fn(*mut EnumFormatEtc, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut EnumFormatEtc) -> u32,
        release: unsafe extern "system" fn(*mut EnumFormatEtc) -> u32,
        next: unsafe extern "system" fn(*mut EnumFormatEtc, u32, *mut FormatEtc, *mut u32) -> i32,
        skip: unsafe extern "system" fn(*mut EnumFormatEtc, u32) -> i32,
        reset: unsafe extern "system" fn(*mut EnumFormatEtc) -> i32,
        clone: unsafe extern "system" fn(*mut EnumFormatEtc, *mut *mut c_void) -> i32,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct EnumFormatEtc {
        vtbl: *const EnumFormatEtcVtbl,
        refs: AtomicU32,
        fmt: FormatEtc,
        index: AtomicU32,
    }

    unsafe extern "system" fn ef_qi(
        this: *mut EnumFormatEtc,
        riid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() || riid.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IENUMFORMATETC {
            unsafe {
                (*this).refs.fetch_add(1, Ordering::Relaxed);
                *out = this.cast();
            }
            S_OK
        } else {
            unsafe { *out = null_mut() };
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn ef_add_ref(this: *mut EnumFormatEtc) -> u32 {
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }
    unsafe extern "system" fn ef_release(this: *mut EnumFormatEtc) -> u32 {
        let prev = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) };
        if prev == 1 {
            drop(unsafe { Box::from_raw(this) });
        }
        prev - 1
    }
    unsafe extern "system" fn ef_next(
        this: *mut EnumFormatEtc,
        celt: u32,
        rgelt: *mut FormatEtc,
        fetched: *mut u32,
    ) -> i32 {
        if rgelt.is_null() {
            return E_INVALIDARG;
        }
        let idx = unsafe { (*this).index.load(Ordering::Relaxed) };
        if celt > 0 && idx == 0 {
            unsafe {
                *rgelt = (*this).fmt;
                (*this).index.store(1, Ordering::Relaxed);
                if !fetched.is_null() {
                    *fetched = 1;
                }
            }
            if celt == 1 { S_OK } else { S_FALSE }
        } else {
            if !fetched.is_null() {
                unsafe { *fetched = 0 };
            }
            S_FALSE
        }
    }
    unsafe extern "system" fn ef_skip(this: *mut EnumFormatEtc, celt: u32) -> i32 {
        let prev = unsafe { (*this).index.load(Ordering::Relaxed) };
        let next = prev.saturating_add(celt);
        unsafe { (*this).index.store(next.min(1), Ordering::Relaxed) };
        if next <= 1 { S_OK } else { S_FALSE }
    }
    unsafe extern "system" fn ef_reset(this: *mut EnumFormatEtc) -> i32 {
        unsafe { (*this).index.store(0, Ordering::Relaxed) };
        S_OK
    }
    unsafe extern "system" fn ef_clone(this: *mut EnumFormatEtc, out: *mut *mut c_void) -> i32 {
        if out.is_null() {
            return E_INVALIDARG;
        }
        let cloned = Box::new(EnumFormatEtc {
            vtbl: &ENUM_FORMAT_ETC_VTBL,
            refs: AtomicU32::new(1),
            fmt: unsafe { (*this).fmt },
            index: AtomicU32::new(unsafe { (*this).index.load(Ordering::Relaxed) }),
        });
        unsafe { *out = Box::into_raw(cloned).cast() };
        S_OK
    }

    static ENUM_FORMAT_ETC_VTBL: EnumFormatEtcVtbl = EnumFormatEtcVtbl {
        query_interface: ef_qi,
        add_ref: ef_add_ref,
        release: ef_release,
        next: ef_next,
        skip: ef_skip,
        reset: ef_reset,
        clone: ef_clone,
    };

    #[allow(dead_code)]
    #[repr(C)]
    struct DataObjectVtbl {
        query_interface:
            unsafe extern "system" fn(*mut DataObject, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut DataObject) -> u32,
        release: unsafe extern "system" fn(*mut DataObject) -> u32,
        get_data:
            unsafe extern "system" fn(*mut DataObject, *const FormatEtc, *mut StgMedium) -> i32,
        get_data_here:
            unsafe extern "system" fn(*mut DataObject, *const FormatEtc, *mut StgMedium) -> i32,
        query_get_data: unsafe extern "system" fn(*mut DataObject, *const FormatEtc) -> i32,
        get_canonical_format_etc:
            unsafe extern "system" fn(*mut DataObject, *const FormatEtc, *mut FormatEtc) -> i32,
        set_data: unsafe extern "system" fn(
            *mut DataObject,
            *const FormatEtc,
            *const StgMedium,
            i32,
        ) -> i32,
        enum_format_etc: unsafe extern "system" fn(*mut DataObject, u32, *mut *mut c_void) -> i32,
        d_advise: unsafe extern "system" fn(
            *mut DataObject,
            *const FormatEtc,
            u32,
            *mut c_void,
            *mut u32,
        ) -> i32,
        d_unadvise: unsafe extern "system" fn(*mut DataObject, u32) -> i32,
        enum_d_advise: unsafe extern "system" fn(*mut DataObject, *mut *mut c_void) -> i32,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct DataObject {
        vtbl: *const DataObjectVtbl,
        refs: AtomicU32,
        cf_format: u16,
        bytes: Vec<u8>,
    }

    fn alloc_hglobal(bytes: &[u8]) -> Option<*mut c_void> {
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if hmem.is_null() {
            return None;
        }
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            unsafe { GlobalFree(hmem) };
            return None;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
            GlobalUnlock(hmem);
        }
        Some(hmem)
    }

    unsafe extern "system" fn do_qi(
        this: *mut DataObject,
        riid: *const Guid,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() || riid.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IDATAOBJECT {
            unsafe {
                (*this).refs.fetch_add(1, Ordering::Relaxed);
                *out = this.cast();
            }
            S_OK
        } else {
            unsafe { *out = null_mut() };
            E_NOINTERFACE
        }
    }
    unsafe extern "system" fn do_add_ref(this: *mut DataObject) -> u32 {
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }
    unsafe extern "system" fn do_release(this: *mut DataObject) -> u32 {
        let prev = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) };
        if prev == 1 {
            drop(unsafe { Box::from_raw(this) });
        }
        prev - 1
    }
    unsafe extern "system" fn do_query_get_data(
        this: *mut DataObject,
        fmt: *const FormatEtc,
    ) -> i32 {
        if fmt.is_null() {
            return E_INVALIDARG;
        }
        let f = unsafe { *fmt };
        if f.cf_format == unsafe { (*this).cf_format }
            && (f.tymed & TYMED_HGLOBAL) != 0
            && (f.dw_aspect == DVASPECT_CONTENT || f.dw_aspect == 0)
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    unsafe extern "system" fn do_get_data(
        this: *mut DataObject,
        fmt: *const FormatEtc,
        medium: *mut StgMedium,
    ) -> i32 {
        if medium.is_null() {
            return E_INVALIDARG;
        }
        let check = unsafe { do_query_get_data(this, fmt) };
        if check != S_OK {
            return check;
        }
        let Some(hmem) = alloc_hglobal(unsafe { &(*this).bytes }) else {
            return E_OUTOFMEMORY;
        };
        unsafe {
            (*medium).tymed = TYMED_HGLOBAL;
            (*medium).hglobal = hmem;
            (*medium).punk_for_release = null_mut();
        }
        S_OK
    }
    unsafe extern "system" fn do_get_data_here(
        _this: *mut DataObject,
        _fmt: *const FormatEtc,
        _medium: *mut StgMedium,
    ) -> i32 {
        E_NOTIMPL
    }
    unsafe extern "system" fn do_canonical(
        _this: *mut DataObject,
        in_fmt: *const FormatEtc,
        out_fmt: *mut FormatEtc,
    ) -> i32 {
        if !out_fmt.is_null() {
            unsafe {
                if !in_fmt.is_null() {
                    *out_fmt = *in_fmt;
                }
                (*out_fmt).ptd = null_mut();
            }
        }
        0x0004_0130 // DATA_S_SAMEFORMATETC
    }
    unsafe extern "system" fn do_set_data(
        _this: *mut DataObject,
        _fmt: *const FormatEtc,
        _medium: *const StgMedium,
        _release: i32,
    ) -> i32 {
        E_NOTIMPL
    }
    unsafe extern "system" fn do_enum_format_etc(
        this: *mut DataObject,
        direction: u32,
        out: *mut *mut c_void,
    ) -> i32 {
        if out.is_null() {
            return E_INVALIDARG;
        }
        if direction != 1 {
            // DATADIR_GET = 1
            unsafe { *out = null_mut() };
            return E_NOTIMPL;
        }
        let enumerator = Box::new(EnumFormatEtc {
            vtbl: &ENUM_FORMAT_ETC_VTBL,
            refs: AtomicU32::new(1),
            fmt: FormatEtc {
                cf_format: unsafe { (*this).cf_format },
                ptd: null_mut(),
                dw_aspect: DVASPECT_CONTENT,
                lindex: -1,
                tymed: TYMED_HGLOBAL,
            },
            index: AtomicU32::new(0),
        });
        unsafe { *out = Box::into_raw(enumerator).cast() };
        S_OK
    }
    unsafe extern "system" fn do_d_advise(
        _this: *mut DataObject,
        _fmt: *const FormatEtc,
        _advf: u32,
        _sink: *mut c_void,
        _conn: *mut u32,
    ) -> i32 {
        OLE_E_ADVISENOTSUPPORTED
    }
    unsafe extern "system" fn do_d_unadvise(_this: *mut DataObject, _conn: u32) -> i32 {
        OLE_E_ADVISENOTSUPPORTED
    }
    unsafe extern "system" fn do_enum_d_advise(
        _this: *mut DataObject,
        out: *mut *mut c_void,
    ) -> i32 {
        if !out.is_null() {
            unsafe { *out = null_mut() };
        }
        OLE_E_ADVISENOTSUPPORTED
    }

    static DATA_OBJECT_VTBL: DataObjectVtbl = DataObjectVtbl {
        query_interface: do_qi,
        add_ref: do_add_ref,
        release: do_release,
        get_data: do_get_data,
        get_data_here: do_get_data_here,
        query_get_data: do_query_get_data,
        get_canonical_format_etc: do_canonical,
        set_data: do_set_data,
        enum_format_etc: do_enum_format_etc,
        d_advise: do_d_advise,
        d_unadvise: do_d_unadvise,
        enum_d_advise: do_enum_d_advise,
    };

    fn build_hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
        let header = DropFilesHeader {
            p_files: std::mem::size_of::<DropFilesHeader>() as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        let mut bytes = Vec::new();
        let hdr_slice = unsafe {
            std::slice::from_raw_parts(
                (&header as *const DropFilesHeader).cast::<u8>(),
                std::mem::size_of::<DropFilesHeader>(),
            )
        };
        bytes.extend_from_slice(hdr_slice);
        for path in paths {
            for unit in path.as_os_str().encode_wide() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            bytes.extend_from_slice(&0u16.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes
    }

    pub fn start_external_drag(payload: &ExternalDragPayload) -> Result<(), String> {
        let (cf_format, bytes) = match payload {
            ExternalDragPayload::Text(text) => {
                if text.is_empty() {
                    return Err("没有可拖出的文本内容".into());
                }
                let mut buf = Vec::with_capacity((text.len() + 1) * 2);
                for unit in text.encode_utf16() {
                    buf.extend_from_slice(&unit.to_le_bytes());
                }
                buf.extend_from_slice(&0u16.to_le_bytes());
                (CF_UNICODETEXT, buf)
            }
            ExternalDragPayload::Files(paths) | ExternalDragPayload::ImageFiles(paths) => {
                if paths.is_empty() {
                    return Err("没有可拖出的有效文件".into());
                }
                (CF_HDROP, build_hdrop_bytes(paths))
            }
        };

        let ole_hr = unsafe { OleInitialize(null()) };
        let drop_source = Box::into_raw(Box::new(DropSource {
            vtbl: &DROP_SOURCE_VTBL,
            refs: AtomicU32::new(1),
        }));
        let data_object = Box::into_raw(Box::new(DataObject {
            vtbl: &DATA_OBJECT_VTBL,
            refs: AtomicU32::new(1),
            cf_format,
            bytes,
        }));
        let mut effect = 0u32;
        unsafe {
            let _ = DoDragDrop(
                data_object.cast(),
                drop_source.cast(),
                DROPEFFECT_COPY,
                &mut effect,
            );
            do_release(data_object);
            ds_release(drop_source);
            if ole_hr == S_OK || ole_hr == S_FALSE {
                OleUninitialize();
            }
        }
        Ok(())
    }
}

pub fn start_external_drag(payload: &crate::platform::ExternalDragPayload) -> Result<(), String> {
    drag_out::start_external_drag(payload)
}

pub fn autostart_entry_needs_refresh(expected_app_path: &str, autostart_arg: &str) -> bool {
    let expected_cmd = format!("{expected_app_path} {autostart_arg}");
    let subkey: Vec<u16> = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "Earth".encode_utf16().chain(std::iter::once(0)).collect();

    for root in [
        windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
        windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE,
    ] {
        if let Some(current) = read_reg_sz(root, &subkey, &value_name) {
            return current.trim() != expected_cmd;
        }
    }
    false
}

fn read_reg_sz(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &[u16],
    value_name: &[u16],
) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};

    let mut byte_len: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS || byte_len < 2 {
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

static SHORTCUT_RECORDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SHORTCUT_ALLOW_SUPER: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SHORTCUT_EVENTS: std::sync::OnceLock<
    std::sync::Mutex<std::collections::VecDeque<crate::platform::NativeShortcutEvent>>,
> = std::sync::OnceLock::new();
static SHORTCUT_REPAINT_CTX: std::sync::OnceLock<std::sync::Mutex<Option<egui::Context>>> =
    std::sync::OnceLock::new();

pub fn install_shortcut_repaint_ctx(ctx: &egui::Context) {
    let slot = SHORTCUT_REPAINT_CTX.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(ctx.clone());
    }
}

pub fn install_system_theme_observer(_ctx: &egui::Context) {}

pub fn system_is_dark() -> Option<bool> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut value: u32 = 1;
    let mut byte_len = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut byte_len,
        )
    };
    if status == ERROR_SUCCESS {
        Some(value == 0)
    } else {
        None
    }
}

pub fn set_shortcut_recording(active: bool, allow_super: bool) {
    SHORTCUT_ALLOW_SUPER.store(allow_super, std::sync::atomic::Ordering::Release);
    SHORTCUT_RECORDING.store(active, std::sync::atomic::Ordering::Release);
    if !active
        && let Some(queue) = SHORTCUT_EVENTS.get()
        && let Ok(mut guard) = queue.lock()
    {
        guard.clear();
    }
}

pub fn poll_native_shortcut_event() -> Option<crate::platform::NativeShortcutEvent> {
    let queue = SHORTCUT_EVENTS.get()?;
    queue.lock().ok()?.pop_front()
}

pub fn native_recording_modifiers() -> Option<(bool, bool, bool, bool)> {
    if !SHORTCUT_RECORDING.load(std::sync::atomic::Ordering::Acquire) {
        return None;
    }
    let (ctrl, alt, shift, super_raw) = read_async_modifiers();
    let allow_super = SHORTCUT_ALLOW_SUPER.load(std::sync::atomic::Ordering::Acquire);
    Some((ctrl, alt, shift, super_raw && allow_super))
}

fn push_shortcut_event(ev: crate::platform::NativeShortcutEvent) {
    let queue =
        SHORTCUT_EVENTS.get_or_init(|| std::sync::Mutex::new(std::collections::VecDeque::new()));
    if let Ok(mut guard) = queue.lock() {
        guard.push_back(ev);
    }
    request_shortcut_repaint();
}

fn request_shortcut_repaint() {
    if let Some(slot) = SHORTCUT_REPAINT_CTX.get()
        && let Ok(guard) = slot.lock()
        && let Some(ctx) = guard.as_ref()
    {
        ctx.request_repaint();
    }
}

fn is_vk_down(vk: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
}

fn read_async_modifiers() -> (bool, bool, bool, bool) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    (
        is_vk_down(VK_CONTROL),
        is_vk_down(VK_MENU),
        is_vk_down(VK_SHIFT),
        is_vk_down(VK_LWIN) || is_vk_down(VK_RWIN),
    )
}

fn is_modifier_vk(vk: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU,
        VK_RSHIFT, VK_RWIN, VK_SHIFT,
    };
    matches!(
        vk,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn handle_windows_msg_hook(msg_ptr: *const core::ffi::c_void) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MAPVK_VSC_TO_VK_EX, MapVirtualKeyW, VK_ESCAPE, VK_PROCESSKEY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MSG, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    if !SHORTCUT_RECORDING.load(std::sync::atomic::Ordering::Acquire) || msg_ptr.is_null() {
        return false;
    }

    let msg = unsafe { &*msg_ptr.cast::<MSG>() };
    match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let mut vk = (msg.wParam & 0xffff) as u16;
            if vk == VK_PROCESSKEY {
                let scancode = ((msg.lParam as usize >> 16) & 0xff) as u32;
                let extended = (msg.lParam as usize & (1usize << 24)) != 0;
                let ext_scancode = scancode | if extended { 0xe000 } else { 0 };
                let resolved = unsafe { MapVirtualKeyW(ext_scancode, MAPVK_VSC_TO_VK_EX) } as u16;
                if resolved != 0 {
                    vk = resolved;
                } else {
                    let fallback = unsafe { MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK_EX) } as u16;
                    if fallback != 0 {
                        vk = fallback;
                    }
                }
            }

            if vk == VK_ESCAPE {
                push_shortcut_event(crate::platform::NativeShortcutEvent::Cancelled);
                return true;
            }

            if is_modifier_vk(vk) {
                request_shortcut_repaint();
                return false;
            }

            let is_repeat = (msg.lParam as usize & (1usize << 30)) != 0;
            if is_repeat {
                return true;
            }

            if let Some(token) = crate::hotkey::win32_vk_to_token(vk) {
                let (ctrl, alt, shift, super_raw) = read_async_modifiers();
                let allow_super = SHORTCUT_ALLOW_SUPER.load(std::sync::atomic::Ordering::Acquire);
                let super_key = super_raw && allow_super;
                if let Some(combo) =
                    crate::hotkey::assemble_shortcut_combo(ctrl, alt, shift, super_key, token)
                {
                    push_shortcut_event(crate::platform::NativeShortcutEvent::Captured(combo));
                } else {
                    push_shortcut_event(crate::platform::NativeShortcutEvent::NeedsModifier);
                }
                return true;
            }
            false
        }
        WM_KEYUP | WM_SYSKEYUP => {
            request_shortcut_repaint();
            false
        }
        _ => false,
    }
}
