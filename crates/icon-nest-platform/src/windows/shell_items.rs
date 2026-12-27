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
    IEnumIDList, ILFree, IShellItem, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHCreateItemFromIDList,
    SHGetDesktopFolder, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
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
        // SHITEMID.cb is a byte count, including for odd-length records.
        let words = bytes
            .chunks(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk.get(1).copied().unwrap_or(0)]))
            .collect();
        Ok(Self { words })
    }

    pub(super) fn as_ptr(&self) -> *const ITEMIDLIST {
        self.words.as_ptr().cast::<ITEMIDLIST>()
    }
}

fn validate_pidl_bytes(bytes: &[u8]) -> Result<usize, PlatformError> {
    if bytes.len() < 2 {
        return Err(PlatformError::InvalidInput(
            "PIDL must contain a terminator".to_owned(),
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
        if item_size < 2 || offset + item_size > bytes.len().saturating_sub(2) {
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
        // two-byte size at the current byte offset.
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
    // The namespace root merges user/public files and virtual Shell items.
    let desktop_folder = unsafe { SHGetDesktopFolder() }
        .map_err(|error| shell_error("SHGetDesktopFolder", error))?;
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
    if enum_hr == windows::Win32::Foundation::S_FALSE {
        return Ok(Vec::new());
    }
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

        // Relative PIDLs returned by the desktop root are already absolute.
        let absolute = child_pidls[0];
        let item_result = unsafe { build_desktop_item(absolute) };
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

    let item_type = if !is_filesystem {
        ItemType::Virtual
    } else if is_link {
        ItemType::Shortcut
    } else if is_folder {
        ItemType::Folder
    } else {
        ItemType::File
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

    let (shortcut_target, product_name) =
        application_metadata(&shell_item, &parsing_name, item_type);
    Ok(DesktopItem {
        shortcut_target,
        product_name,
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

// Read properties on the enumeration worker. Never resolve, launch or repair links.
fn application_metadata(item: &IShellItem, path: &str, kind: ItemType) -> (String, String) {
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_FileDescription, PKEY_Link_TargetParsingPath, PKEY_Software_ProductName,
    };
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
    use windows_core::{HSTRING, Interface};
    fn fixed(path: &str) -> bool {
        path.as_bytes().get(1..3) == Some(b":\\")
            && path.as_bytes()[0].is_ascii_alphabetic()
            && unsafe { GetDriveTypeW(&HSTRING::from(&path[..3])) == 3 }
    }
    if !matches!(kind, ItemType::File | ItemType::Shortcut) || !fixed(path) {
        return Default::default();
    }
    // SAFETY: Shell items live in this apartment. GetString transfers a
    // CoTaskMem string, consumed once. Only query local executable targets.
    unsafe {
        let target = if kind == ItemType::Shortcut {
            item.cast::<IShellItem2>()
                .and_then(|i| i.GetString(&PKEY_Link_TargetParsingPath))
                .map(|p| take_pwstr(p))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let file = if target.is_empty() { path } else { &target };
        let product = if file.to_ascii_lowercase().ends_with(".exe") && fixed(file) {
            let exe: windows_core::Result<IShellItem2> =
                SHCreateItemFromParsingName(&HSTRING::from(file), None);
            exe.and_then(|i| {
                i.GetString(&PKEY_Software_ProductName)
                    .or_else(|_| i.GetString(&PKEY_FileDescription))
            })
            .map(|p| take_pwstr(p))
            .unwrap_or_default()
        } else {
            String::new()
        };
        (target, product)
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
        let odd = STANDARD.encode([3u8, 0, 42, 0, 0]);
        let pidl = OwnedPidl::decode(&odd).unwrap();
        assert_eq!(unsafe { serialize_pidl(pidl.as_ptr()) }.unwrap(), odd);
        let bytes = [4u8, 0, 0x34, 0x12, 0, 0];
        let id = STANDARD.encode(bytes);
        let pidl = OwnedPidl::decode(&id).unwrap();
        assert_eq!(pidl.words, vec![4, 0x1234, 0]);
        assert_eq!(unsafe { serialize_pidl(pidl.as_ptr()) }.unwrap(), id);
    }

    #[test]
    fn renamed_shortcut_reads_target_without_launching_it() {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
        use windows::Win32::UI::Shell::{IShellLinkW, SHCreateItemFromParsingName, ShellLink};
        use windows_core::{HSTRING, Interface};
        let _com = ComGuard::enter().unwrap();
        let file = std::env::temp_dir().join(format!("{}.lnk", uuid::Uuid::new_v4()));
        let target = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\notepad.exe");
        let path = HSTRING::from(file.as_path());
        // SAFETY: COM is initialized and interfaces remain on this thread.
        let (name, product) = unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target.as_path())).unwrap();
            link.cast::<IPersistFile>()
                .unwrap()
                .Save(&path, true)
                .unwrap();
            let item: IShellItem = SHCreateItemFromParsingName(&path, None).unwrap();
            application_metadata(&item, &file.to_string_lossy(), ItemType::Shortcut)
        };
        std::fs::remove_file(file).unwrap();
        assert!(name.to_lowercase().ends_with("notepad.exe"), "{name}");
        assert!(!product.is_empty());
    }
}
