//! Desktop Shell enumeration and serialized PIDL identity helpers.

use std::ffi::c_void;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use icon_nest_domain::{DesktopItem, ItemCapabilities, ItemId, ItemType};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemServices::{
    SFGAO_CANDELETE, SFGAO_CANRENAME, SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_LINK,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_SFObject, FOLDERID_Desktop, IEnumIDList, ILCombine, ILFree, IShellFolder, IShellItem,
    SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHCreateItemFromIDList, SHGetKnownFolderIDList,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};

use crate::PlatformError;

use super::com::ComGuard;

/// Decoded PIDL stored in 16-bit words so the allocation is correctly aligned
/// for Shell APIs that read the length prefix as a `u16`.
#[derive(Debug, Clone)]
pub(super) struct OwnedPidl {
    words: Vec<u16>,
}

impl OwnedPidl {
    pub(super) fn decode(item_id: &str) -> Result<Self, PlatformError> {
        let bytes = STANDARD.decode(item_id.as_bytes()).map_err(|error| {
            PlatformError::InvalidInput(format!("invalid PIDL Base64: {error}"))
        })?;
        let size = validate_pidl_bytes(&bytes)?;
        debug_assert_eq!(size, bytes.len());
        let mut words = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.as_chunks::<2>().0 {
            words.push(u16::from_le_bytes(*chunk));
        }
        Ok(Self { words })
    }

    pub(super) fn as_ptr(&self) -> *const ITEMIDLIST {
        self.words.as_ptr().cast::<ITEMIDLIST>()
    }
}

fn validate_pidl_bytes(bytes: &[u8]) -> Result<usize, PlatformError> {
    if bytes.len() < 2 || !bytes.len().is_multiple_of(2) {
        return Err(PlatformError::InvalidInput(
            "PIDL must be non-empty and contain an even number of bytes".to_owned(),
        ));
    }
    let mut offset = 0usize;
    loop {
        if offset + 2 > bytes.len() {
            return Err(PlatformError::InvalidInput(
                "PIDL is missing its terminating NUL".to_owned(),
            ));
        }
        let item_size = usize::from(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]));
        if item_size == 0 {
            if offset + 2 != bytes.len() {
                return Err(PlatformError::InvalidInput(
                    "PIDL contains trailing bytes after its terminator".to_owned(),
                ));
            }
            return Ok(bytes.len());
        }
        if item_size < 2
            || !item_size.is_multiple_of(2)
            || offset + item_size > bytes.len().saturating_sub(2)
        {
            return Err(PlatformError::InvalidInput(
                "PIDL contains an invalid item length".to_owned(),
            ));
        }
        offset += item_size;
    }
}

/// SAFETY: `pidl` must point to a valid NUL-terminated PIDL.
pub(super) unsafe fn pidl_byte_len(pidl: *const ITEMIDLIST) -> Result<usize, PlatformError> {
    if pidl.is_null() {
        return Err(PlatformError::InvalidInput("PIDL is null".to_owned()));
    }
    let mut offset = 0usize;
    loop {
        // SAFETY: Caller guarantees a valid PIDL; each item starts with its
        // two-byte size at the current aligned offset.
        let item_size = unsafe { (pidl.cast::<u8>().add(offset).cast::<u16>()).read_unaligned() };
        if item_size == 0 {
            return Ok(offset + 2);
        }
        let item_size = usize::from(item_size);
        if item_size < 2 || offset > 64 * 1024 {
            return Err(PlatformError::InvalidInput(
                "PIDL contains an invalid item length".to_owned(),
            ));
        }
        offset = offset.saturating_add(item_size);
    }
}

/// SAFETY: `pidl` must point to a valid NUL-terminated PIDL.
pub(super) unsafe fn serialize_pidl(pidl: *const ITEMIDLIST) -> Result<ItemId, PlatformError> {
    // SAFETY: Caller supplies a valid PIDL; `pidl_byte_len` validates its
    // terminator before the buffer is read.
    let byte_len = unsafe { pidl_byte_len(pidl)? };
    // SAFETY: The preceding length walk establishes that `byte_len` bytes are
    // readable from the PIDL allocation.
    let bytes = unsafe { std::slice::from_raw_parts(pidl.cast::<u8>(), byte_len) };
    Ok(STANDARD.encode(bytes))
}

pub(super) fn enumerate_desktop_items() -> Result<Vec<DesktopItem>, PlatformError> {
    let _com = ComGuard::enter()?;
    // SAFETY: COM is initialized on this thread and all returned PIDLs/items
    // are confined to this function.
    unsafe { enumerate_desktop_items_inner() }
}

unsafe fn enumerate_desktop_items_inner() -> Result<Vec<DesktopItem>, PlatformError> {
    // SAFETY: `FOLDERID_Desktop` is a valid known-folder identifier.
    let desktop_pidl = unsafe { SHGetKnownFolderIDList(&FOLDERID_Desktop, 0, None) }
        .map_err(|error| shell_error("SHGetKnownFolderIDList(Desktop)", error))?;
    // SAFETY: `desktop_pidl` is a valid absolute Desktop PIDL.
    let result = unsafe { enumerate_under_desktop(desktop_pidl) };
    // SAFETY: `desktop_pidl` was allocated by `SHGetKnownFolderIDList`.
    unsafe { CoTaskMemFree(Some(desktop_pidl.cast::<c_void>())) };
    result
}

/// SAFETY: `desktop_pidl` must be a valid absolute Desktop PIDL.
unsafe fn enumerate_under_desktop(
    desktop_pidl: *mut ITEMIDLIST,
) -> Result<Vec<DesktopItem>, PlatformError> {
    // SAFETY: The caller provides a valid absolute Desktop PIDL.
    let desktop_item: IShellItem = unsafe { SHCreateItemFromIDList(desktop_pidl) }
        .map_err(|error| shell_error("SHCreateItemFromIDList(Desktop)", error))?;
    // SAFETY: `BHID_SFObject` is a valid Shell bind handler; `IShellFolder` is
    // the documented interface returned for a folder item.
    let desktop_folder: IShellFolder = unsafe {
        desktop_item
            .BindToHandler(None, &BHID_SFObject)
            .map_err(|error| shell_error("bind desktop IShellFolder", error))?
    };

    let mut enum_slot: Option<IEnumIDList> = None;
    // SAFETY: `desktop_folder` is a live Shell folder and `enum_slot` is a
    // valid out pointer. Window ownership is not required for enumeration.
    let enum_hr = unsafe {
        desktop_folder.EnumObjects(
            HWND::default(),
            (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32,
            &mut enum_slot,
        )
    };
    enum_hr
        .ok()
        .map_err(|error| shell_error("IShellFolder::EnumObjects", error))?;
    let enumerator = enum_slot.ok_or_else(|| PlatformError::Shell {
        hresult: 0,
        message: "desktop enumeration returned no iterator".to_owned(),
    })?;

    let mut items = Vec::new();
    loop {
        let mut child_pidls: [*mut ITEMIDLIST; 1] = [std::ptr::null_mut()];
        let mut fetched = 0u32;
        // SAFETY: The iterator and output slot are valid; `Next` transfers one
        // allocated child PIDL to `child_pidls`.
        let next_hr = unsafe { enumerator.Next(&mut child_pidls, Some(&mut fetched)) };
        if next_hr.is_err() {
            return Err(shell_error("IEnumIDList::Next", next_hr.into()));
        }
        if fetched == 0 || child_pidls[0].is_null() {
            break;
        }

        // SAFETY: `desktop_pidl` and `child_pidls[0]` are valid PIDLs; the
        // result is a newly allocated absolute PIDL.
        let relative = child_pidls[0];
        let absolute = unsafe { ILCombine(Some(desktop_pidl), Some(relative)) };
        // SAFETY: `relative` is owned by this iteration after `Next`.
        unsafe { ILFree(Some(relative)) };
        if absolute.is_null() {
            return Err(PlatformError::Shell {
                hresult: 0,
                message: "ILCombine failed for a desktop item".to_owned(),
            });
        }

        let item_result = unsafe { build_desktop_item(absolute) };
        // SAFETY: `absolute` was allocated by `ILCombine` and is no longer
        // needed after the item fields have been copied.
        unsafe { ILFree(Some(absolute)) };
        items.push(item_result?);
    }

    items.sort_by(|left, right| {
        let left_name = left.effective_display_name().to_lowercase();
        let right_name = right.effective_display_name().to_lowercase();
        left_name
            .cmp(&right_name)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(items)
}

/// SAFETY: `absolute_pidl` must be a valid absolute PIDL allocated for the
/// duration of this call.
unsafe fn build_desktop_item(
    absolute_pidl: *const ITEMIDLIST,
) -> Result<DesktopItem, PlatformError> {
    // SAFETY: Caller supplies a valid absolute PIDL.
    let id = unsafe { serialize_pidl(absolute_pidl)? };
    // SAFETY: Caller supplies a valid absolute PIDL.
    let shell_item: IShellItem = unsafe { SHCreateItemFromIDList(absolute_pidl) }
        .map_err(|error| shell_error("SHCreateItemFromIDList", error))?;

    // SAFETY: `shell_item` is a live Shell item implementing `GetDisplayName`.
    let display_name = unsafe {
        shell_item
            .GetDisplayName(SIGDN_NORMALDISPLAY)
            .map_err(|error| shell_error("Shell display name", error))?
    };
    // SAFETY: The Shell allocated this PWSTR with `CoTaskMemAlloc`.
    let display_name = unsafe { take_pwstr(display_name) };

    // SAFETY: `SIGDN_DESKTOPABSOLUTEPARSING` is a valid display-name form.
    let parsing_name = unsafe { shell_item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }
        .map(|value| unsafe { take_pwstr(value) })
        .unwrap_or_default();
    let icon_key = if parsing_name.is_empty() {
        id.clone()
    } else {
        parsing_name.clone()
    };

    let requested =
        SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_LINK | SFGAO_CANRENAME | SFGAO_CANDELETE;
    // SAFETY: `shell_item` is live and `requested` is a valid SFGAO mask.
    let attrs = unsafe { shell_item.GetAttributes(requested) }
        .map_err(|error| shell_error("IShellItem::GetAttributes", error))?;
    let is_filesystem = (attrs & SFGAO_FILESYSTEM).0 != 0;
    let is_folder = (attrs & SFGAO_FOLDER).0 != 0;
    let is_link = (attrs & SFGAO_LINK).0 != 0;
    let can_rename = (attrs & SFGAO_CANRENAME).0 != 0;
    let can_delete = (attrs & SFGAO_CANDELETE).0 != 0;

    let item_type = if is_link {
        ItemType::Shortcut
    } else if is_folder {
        ItemType::Folder
    } else if is_filesystem {
        ItemType::File
    } else {
        ItemType::Virtual
    };
    let capabilities = if is_filesystem {
        ItemCapabilities {
            can_open: true,
            can_rename,
            can_delete,
            can_drag_out: true,
            can_accept_drop: is_folder,
        }
    } else {
        ItemCapabilities::virtual_item()
    };

    Ok(DesktopItem {
        id,
        display_name,
        parsing_name,
        item_type,
        capabilities,
        icon_key,
    })
}

/// SAFETY: `value` must be a valid NUL-terminated PWSTR allocated with
/// `CoTaskMemAlloc`.
pub(super) unsafe fn take_pwstr(value: windows_core::PWSTR) -> String {
    // SAFETY: The caller guarantees a valid NUL-terminated allocation.
    let text = unsafe { value.to_string() }.unwrap_or_default();
    // SAFETY: The pointer came from a Shell API documented to allocate with
    // `CoTaskMemAlloc`.
    unsafe { CoTaskMemFree(Some(value.0.cast::<c_void>())) };
    text
}

pub(super) fn shell_error(context: &str, error: windows_core::Error) -> PlatformError {
    let hresult = error.code().0;
    if hresult == windows::Win32::Foundation::E_ACCESSDENIED.0 {
        return PlatformError::AccessDenied(format!("{context}: {error}"));
    }
    PlatformError::Shell {
        hresult,
        message: format!("{context}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_truncated_and_non_terminated_pidls() {
        assert!(validate_pidl_bytes(&[]).is_err());
        assert!(validate_pidl_bytes(&[0, 1]).is_err());
        assert!(validate_pidl_bytes(&[0, 0, 1]).is_err());
        assert!(validate_pidl_bytes(&[4, 0, 1, 2, 0]).is_err());
        assert!(validate_pidl_bytes(&[4, 0, 1, 2, 0, 0]).is_ok());
    }

    #[test]
    fn round_trips_serialized_pidl() {
        let bytes = [4u8, 0, 0x34, 0x12, 0, 0];
        let id = STANDARD.encode(bytes);
        let pidl = OwnedPidl::decode(&id).unwrap();
        assert_eq!(pidl.words, vec![4, 0x1234, 0]);
        assert_eq!(unsafe { serialize_pidl(pidl.as_ptr()) }.unwrap(), id);
    }
}
