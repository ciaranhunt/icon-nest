//! HKCU Run-key registration for "start with Windows".

use std::mem::size_of;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
};
use windows::core::{PCWSTR, w};

use crate::PlatformError;

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE_NAME: PCWSTR = w!("IconNest");

pub(super) fn set_start_with_windows(enabled: bool) -> Result<(), PlatformError> {
    let mut key = HKEY::default();
    // SAFETY: Output pointer is valid and the key path is a static,
    // NUL-terminated wide string.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status != WIN32_ERROR(0) {
        return Err(PlatformError::Io(format!(
            "could not open HKCU Run key (Win32 error {})",
            status.0
        )));
    }

    let result = if enabled {
        write_command(key)
    } else {
        delete_command(key)
    };
    // SAFETY: `key` was opened by `RegCreateKeyExW` above.
    unsafe {
        let _ = RegCloseKey(key);
    }
    result
}

fn write_command(key: HKEY) -> Result<(), PlatformError> {
    let exe = std::env::current_exe()
        .map_err(|error| PlatformError::Io(format!("could not locate executable: {error}")))?;
    let command = format!("\"{}\" --autostart", exe.display());
    let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes_len = wide.len().saturating_mul(size_of::<u16>());
    // SAFETY: `wide` remains alive during the call and is a NUL-terminated
    // UTF-16 buffer with an explicit byte length that includes the terminator.
    let status = unsafe {
        RegSetValueExW(
            key,
            VALUE_NAME,
            None,
            REG_SZ,
            Some(std::slice::from_raw_parts(
                wide.as_ptr().cast::<u8>(),
                bytes_len,
            )),
        )
    };
    if status != WIN32_ERROR(0) {
        return Err(PlatformError::Io(format!(
            "could not write IconNest startup value (Win32 error {})",
            status.0
        )));
    }
    Ok(())
}

fn delete_command(key: HKEY) -> Result<(), PlatformError> {
    // SAFETY: `key` is a live HKCU Run key.
    let status = unsafe { RegDeleteValueW(key, VALUE_NAME) };
    if status == ERROR_FILE_NOT_FOUND || status == WIN32_ERROR(0) {
        return Ok(());
    }
    Err(PlatformError::Io(format!(
        "could not remove IconNest startup value (Win32 error {})",
        status.0
    )))
}
