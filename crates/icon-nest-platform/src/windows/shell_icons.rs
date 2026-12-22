//! Desktop icon bitmap extraction into straight-alpha RGBA8.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use icon_nest_domain::ItemId;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
    ReleaseDC, SelectObject,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromIDList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_PIDL, SHGetFileInfoW, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};

use crate::{IconBitmap, PlatformError};

use super::com::ComGuard;
use super::shell_items::OwnedPidl;

const MAX_ICON_SIZE: u32 = 512;

pub(super) fn extract_icon(
    item_id: &ItemId,
    size_px: u32,
    dpi: u32,
) -> Result<IconBitmap, PlatformError> {
    if !(1..=MAX_ICON_SIZE).contains(&size_px) {
        return Err(PlatformError::InvalidInput(format!(
            "icon size must be within 1..={MAX_ICON_SIZE}"
        )));
    }
    let pidl = OwnedPidl::decode(item_id)?;
    let scale = dpi.max(1) as f32 / 96.0;
    let _com = ComGuard::enter()?;

    // SAFETY: COM is initialized and `pidl` is a valid absolute PIDL. Any
    // returned GDI bitmap is owned exclusively by this function.
    if let Ok(bitmap) = unsafe { extract_with_image_factory(pidl.as_ptr(), size_px, scale) } {
        return Ok(bitmap);
    }
    // SAFETY: Same PIDL remains valid for the fallback extraction path.
    if let Ok(bitmap) = unsafe { extract_with_file_info(pidl.as_ptr(), size_px, scale) } {
        return Ok(bitmap);
    }
    Ok(IconBitmap::placeholder(size_px, scale))
}

/// SAFETY: `pidl` must point to a valid absolute PIDL. COM must be initialized.
unsafe fn extract_with_image_factory(
    pidl: *const windows::Win32::UI::Shell::Common::ITEMIDLIST,
    size_px: u32,
    scale: f32,
) -> Result<IconBitmap, PlatformError> {
    // SAFETY: `SHCreateItemFromIDList` queries the image-factory interface.
    let factory: IShellItemImageFactory = unsafe { SHCreateItemFromIDList(pidl) }
        .map_err(|error| super::shell_items::shell_error("create item image factory", error))?;
    let side = i32::try_from(size_px).unwrap_or(i32::MAX);
    // SAFETY: `factory` is a live Shell interface and the requested size is
    // non-zero.
    let bitmap = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY) }
        .map_err(|error| {
            super::shell_items::shell_error("IShellItemImageFactory::GetImage", error)
        })?;
    // SAFETY: `bitmap` is owned by this function and is released exactly once.
    let result = unsafe { hbitmap_to_rgba(bitmap, scale) };
    // SAFETY: The bitmap is no longer used after pixel conversion.
    unsafe {
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
    }
    result
}

/// SAFETY: `pidl` must point to a valid absolute PIDL. COM must be initialized.
unsafe fn extract_with_file_info(
    pidl: *const windows::Win32::UI::Shell::Common::ITEMIDLIST,
    size_px: u32,
    scale: f32,
) -> Result<IconBitmap, PlatformError> {
    let mut info = SHFILEINFOW::default();
    // SAFETY: `pidl` is a valid PIDL and `info` is correctly sized.
    let result = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(pidl.cast::<u16>()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            u32::try_from(size_of::<SHFILEINFOW>()).unwrap_or(u32::MAX),
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if result == 0 || info.hIcon.0.is_null() {
        return Err(PlatformError::NotSupported(
            "Shell could not extract this desktop icon".to_owned(),
        ));
    }
    // SAFETY: `info.hIcon` is an owned icon returned by SHGetFileInfoW.
    let bitmap_result = unsafe { draw_icon_to_rgba(info.hIcon, size_px, scale) };
    // SAFETY: `SHGetFileInfoW` transferred ownership of `hIcon` to us.
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    bitmap_result
}

/// SAFETY: `bitmap` must be a valid HBITMAP.
unsafe fn hbitmap_to_rgba(bitmap: HBITMAP, scale: f32) -> Result<IconBitmap, PlatformError> {
    if bitmap.0.is_null() {
        return Err(PlatformError::InvalidInput(
            "Shell returned a null icon bitmap".to_owned(),
        ));
    }
    let mut object = BITMAP::default();
    // SAFETY: `bitmap` is a valid GDI bitmap handle.
    let copied = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            i32::try_from(size_of::<BITMAP>()).unwrap_or(i32::MAX),
            Some((&mut object as *mut BITMAP).cast::<c_void>()),
        )
    };
    if copied == 0 || object.bmWidth <= 0 || object.bmHeight <= 0 {
        return Err(PlatformError::InvalidInput(
            "icon bitmap dimensions are invalid".to_owned(),
        ));
    }
    let width = object.bmWidth as u32;
    let height = object.bmHeight as u32;
    let pixel_count = usize::try_from(width)
        .ok()
        .and_then(|value| {
            usize::try_from(height)
                .ok()
                .and_then(|height| value.checked_mul(height))
        })
        .ok_or_else(|| PlatformError::InvalidInput("icon dimensions overflow".to_owned()))?;
    let byte_count = pixel_count
        .checked_mul(4)
        .ok_or_else(|| PlatformError::InvalidInput("icon buffer overflow".to_owned()))?;
    let mut bgra = vec![0u8; byte_count];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: object.bmWidth,
            biHeight: -object.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: A screen DC is valid for GetDIBits and is released below.
    let hdc: HDC = unsafe { GetDC(None) };
    if hdc.0.is_null() {
        return Err(PlatformError::Io(
            "GetDC failed while reading an icon bitmap".to_owned(),
        ));
    }
    // SAFETY: `hdc` and `bitmap` are valid, `bgra` is large enough for a
    // top-down 32-bit buffer, and `info` describes that buffer.
    let lines = unsafe {
        GetDIBits(
            hdc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    // SAFETY: Balances the successful `GetDC`.
    unsafe {
        ReleaseDC(None, hdc);
    }
    if lines != i32::try_from(height).unwrap_or(i32::MAX) {
        return Err(PlatformError::Io(
            "GetDIBits could not read the icon bitmap".to_owned(),
        ));
    }
    Ok(bgra_to_icon_bitmap(width, height, bgra, scale))
}

/// SAFETY: `icon` must be a valid HICON.
unsafe fn draw_icon_to_rgba(
    icon: HICON,
    size_px: u32,
    scale: f32,
) -> Result<IconBitmap, PlatformError> {
    let side = i32::try_from(size_px)
        .map_err(|_| PlatformError::InvalidInput("icon size does not fit in an i32".to_owned()))?;
    let byte_count = usize::try_from(size_px)
        .ok()
        .and_then(|value| value.checked_mul(value))
        .and_then(|value| value.checked_mul(4))
        .ok_or_else(|| PlatformError::InvalidInput("icon buffer overflow".to_owned()))?;

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = ptr::null_mut();
    // SAFETY: `info` describes a valid top-down 32-bit DIB.
    let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
        .map_err(|error| PlatformError::Io(format!("CreateDIBSection failed: {error}")))?;
    if bits.is_null() {
        // SAFETY: `bitmap` was just created and is no longer needed.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return Err(PlatformError::Io(
            "CreateDIBSection returned no pixel storage".to_owned(),
        ));
    }
    // SAFETY: Zeroing the new DIB guarantees transparent pixels before drawing.
    unsafe {
        ptr::write_bytes(bits.cast::<u8>(), 0, byte_count);
    }
    // SAFETY: The memory DC is created for rendering the icon.
    let memory_dc = unsafe { CreateCompatibleDC(None) };
    if memory_dc.0.is_null() {
        // SAFETY: `bitmap` is owned here.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return Err(PlatformError::Io(
            "CreateCompatibleDC failed while rendering an icon".to_owned(),
        ));
    }
    // SAFETY: `memory_dc` and `bitmap` are valid.
    let old = unsafe { SelectObject(memory_dc, HGDIOBJ(bitmap.0)) };
    // SAFETY: Drawing a valid HICON into a valid memory DC with a zeroed
    // opaque alpha channel.
    let draw_result = unsafe { DrawIconEx(memory_dc, 0, 0, icon, side, side, 0, None, DI_NORMAL) };
    // SAFETY: Restore and release every GDI resource before copying pixels.
    unsafe {
        SelectObject(memory_dc, old);
        let _ = DeleteDC(memory_dc);
    }
    if let Err(error) = draw_result {
        // SAFETY: `bitmap` is no longer selected into a DC.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return Err(PlatformError::Io(format!("DrawIconEx failed: {error}")));
    }
    // SAFETY: `bits` points to `size_px * size_px * 4` bytes in the live DIB.
    let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), byte_count) }.to_vec();
    // SAFETY: The pixel copy is complete and the bitmap is no longer needed.
    unsafe {
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
    }
    Ok(bgra_to_icon_bitmap(size_px, size_px, bgra, scale))
}

fn bgra_to_icon_bitmap(width: u32, height: u32, mut bgra: Vec<u8>, scale: f32) -> IconBitmap {
    let all_alpha_zero = bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0);
    let mut rgba = Vec::with_capacity(bgra.len());
    for pixel in bgra.as_chunks_mut::<4>().0 {
        let blue = pixel[0];
        let green = pixel[1];
        let red = pixel[2];
        let mut alpha = pixel[3];
        if all_alpha_zero {
            alpha = if red == 0 && green == 0 && blue == 0 {
                0
            } else {
                255
            };
        }
        rgba.extend_from_slice(&[red, green, blue, alpha]);
    }
    IconBitmap {
        width,
        height,
        rgba,
        scale,
    }
}
