//! Monitor enumeration with stable keys and Per-Monitor DPI awareness.

use std::ffi::c_void;
use std::mem::size_of;

use icon_nest_domain::{MonitorSnapshot, PixelRect};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW,
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
use windows::core::PCWSTR;
use windows_core::BOOL;

use crate::PlatformError;

const USER_DEFAULT_SCREEN_DPI: f32 = 96.0;

struct RawMonitor {
    hmonitor: HMONITOR,
    info: MONITORINFOEXW,
}

pub(super) fn enumerate_monitors() -> Result<Vec<MonitorSnapshot>, PlatformError> {
    let mut raw_monitors: Vec<RawMonitor> = Vec::new();
    // SAFETY: `enum_monitor` is a valid callback and the opaque pointer points
    // to a live `Vec` for the duration of `EnumDisplayMonitors`.
    let result = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor),
            LPARAM((&raw mut raw_monitors).cast::<c_void>() as isize),
        )
    };
    if !result.as_bool() {
        return Err(PlatformError::DesktopUnavailable(
            "EnumDisplayMonitors failed".to_owned(),
        ));
    }
    if raw_monitors.is_empty() {
        return Err(PlatformError::DesktopUnavailable(
            "Windows reported no active monitors".to_owned(),
        ));
    }

    let mut snapshots = Vec::with_capacity(raw_monitors.len());
    for raw in raw_monitors {
        if let Some(snapshot) = monitor_snapshot(raw) {
            snapshots.push(snapshot);
        }
    }
    if snapshots.is_empty() {
        return Err(PlatformError::DesktopUnavailable(
            "no monitor had a valid work area".to_owned(),
        ));
    }
    snapshots.sort_by(|left, right| {
        right
            .is_primary
            .cmp(&left.is_primary)
            .then_with(|| left.bounds.y.cmp(&right.bounds.y))
            .then_with(|| left.bounds.x.cmp(&right.bounds.x))
            .then_with(|| left.key.cmp(&right.key))
    });
    Ok(snapshots)
}

unsafe extern "system" fn enum_monitor(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `lparam` is the Vec pointer supplied by `enumerate_monitors`.
    let collected = unsafe { &mut *(lparam.0 as *mut Vec<RawMonitor>) };
    // SAFETY: `hmonitor` is a valid monitor handle and `info` is sized.
    if unsafe { GetMonitorInfoW(hmonitor, &mut info.monitorInfo) }.as_bool() {
        collected.push(RawMonitor { hmonitor, info });
    }
    BOOL(1)
}

fn monitor_snapshot(raw: RawMonitor) -> Option<MonitorSnapshot> {
    let device_name = wide_to_string(&raw.info.szDevice);
    let device_name = if device_name.is_empty() {
        "\\\\.\\DISPLAY".to_owned()
    } else {
        device_name
    };

    let bounds_rect = raw.info.monitorInfo.rcMonitor;
    let work_rect = raw.info.monitorInfo.rcWork;
    let bounds = rect_to_pixel(bounds_rect)?;
    let work_area = rect_to_pixel(work_rect)?;
    if !bounds.contains(work_area) {
        return None;
    }

    let (device_id, primary_from_devices, dpi_x) = display_device_info(&device_name);
    let scale_factor = dpi_from_monitor(raw.hmonitor, dpi_x);
    let is_primary = raw.info.monitorInfo.dwFlags & 1 != 0 || primary_from_devices;
    let key_basis = if device_id.is_empty() {
        format!("{}:{}x{}", device_name, bounds.width, bounds.height)
    } else {
        format!("{device_name}|{device_id}")
    };
    let key = format!("monitor:{:016x}", fnv1a64(key_basis.as_bytes()));
    Some(MonitorSnapshot {
        key,
        device_name,
        bounds,
        work_area,
        scale_factor,
        is_primary,
    })
}

fn display_device_info(device_name: &str) -> (String, bool, u32) {
    let wide: Vec<u16> = device_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut device = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `wide` is NUL-terminated and `device` has a valid `cb`.
    let ok = unsafe {
        EnumDisplayDevicesW(
            PCWSTR(wide.as_ptr()),
            0,
            &mut device,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
    };
    if !ok.as_bool() {
        return (String::new(), false, 0);
    }
    let interface_id = wide_to_string(&device.DeviceID);
    let device_key = wide_to_string(&device.DeviceKey);
    let id = if interface_id.is_empty() {
        device_key
    } else {
        interface_id
    };
    let primary = device.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE)
        || device
            .StateFlags
            .contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
            && device.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE);
    (id, primary, 0)
}

fn dpi_from_monitor(hmonitor: HMONITOR, _fallback: u32) -> f32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    // SAFETY: `hmonitor` is valid and both output pointers are writable.
    let ok = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let dpi = if ok.is_ok() && dpi_x > 0 {
        dpi_x
    } else {
        u32::from(USER_DEFAULT_SCREEN_DPI as u16)
    };
    let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI;
    if scale.is_finite() && (0.5..=4.0).contains(&scale) {
        scale
    } else {
        1.0
    }
}

fn rect_to_pixel(rect: RECT) -> Option<PixelRect> {
    let width = rect.right.checked_sub(rect.left)?;
    let height = rect.bottom.checked_sub(rect.top)?;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(PixelRect::new(
        rect.left,
        rect.top,
        width as u32,
        height as u32,
    ))
}

fn wide_to_string(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
