//! Windows Shell operations: open, rename, and recycle-bin deletion.

mod result;
use result::OperationResult;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_core::ComObject;

use icon_nest_domain::{DesktopItem, ItemId};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IBindCtx};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION,
    FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FOLDERID_Desktop, FileOperation, IFileOperation,
    IFileOperationProgressSink, IShellItem, KF_FLAG_DEFAULT, SEE_MASK_INVOKEIDLIST,
    SHCreateItemFromIDList, SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SHGetKnownFolderPath,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

use crate::PlatformError;

use super::com::ComGuard;
use super::shell_items::{OwnedPidl, enumerate_desktop_items, shell_error, take_pwstr};

const DELETE_FLAGS: FILEOPERATION_FLAGS =
    FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0 | FOF_WANTNUKEWARNING.0);
const COPY_FLAGS: FILEOPERATION_FLAGS =
    FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0 | FOF_RENAMEONCOLLISION.0);

pub(super) fn open_item(item_id: &ItemId) -> Result<(), PlatformError> {
    let pidl = OwnedPidl::decode(item_id)?;
    let _com = ComGuard::enter()?;
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>())
            .map_err(|_| PlatformError::InvalidInput("SHELLEXECUTEINFO too large".to_owned()))?,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpIDList: pidl.as_ptr().cast_mut().cast(),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialized and `lpIDList` points to a valid
    // absolute PIDL for the duration of the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|error| map_shell_error("open item", error))
}

pub(super) fn rename_item(item_id: &ItemId, new_name: &str) -> Result<DesktopItem, PlatformError> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(PlatformError::InvalidInput(
            "new name must not be empty".to_owned(),
        ));
    }
    if trimmed.contains(['/', '\\', '\0']) {
        return Err(PlatformError::InvalidInput(
            "new name must not contain path separators".to_owned(),
        ));
    }

    let pidl = OwnedPidl::decode(item_id)?;
    let _com = ComGuard::enter()?;
    // SAFETY: COM is initialized and the PIDL is valid.
    let item: IShellItem = unsafe { SHCreateItemFromIDList(pidl.as_ptr()) }
        .map_err(|error| map_shell_error("resolve item for rename", error))?;
    // SAFETY: COM is initialized on this STA thread.
    let operation: IFileOperation = unsafe {
        CoCreateInstance(
            &FileOperation,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
    }
    .map_err(|error| map_shell_error("create IFileOperation", error))?;
    let result = ComObject::new(OperationResult::default());
    // SAFETY: The interface is live and flags request an undoable
    // Shell rename.
    unsafe {
        operation
            .SetOperationFlags(FOF_ALLOWUNDO)
            .map_err(|error| map_shell_error("set rename flags", error))?;
        let wide: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
        operation
            .RenameItem(
                &item,
                PCWSTR(wide.as_ptr()),
                &result.to_interface::<IFileOperationProgressSink>(),
            )
            .map_err(|error| map_shell_error("queue rename", error))?;
        operation
            .PerformOperations()
            .map_err(|error| map_shell_error("perform rename", error))?;
        let aborted = operation
            .GetAnyOperationsAborted()
            .map_err(|error| map_shell_error("check rename result", error))?;
        if aborted.as_bool() {
            return Err(PlatformError::UserCancelled);
        }
    }

    let path = result.get().take()?;
    resolve_result(&enumerate_desktop_items()?, Path::new(&path))
}

fn resolve_result(items: &[DesktopItem], path: &Path) -> Result<DesktopItem, PlatformError> {
    items
        .iter()
        .find(|item| {
            !item.parsing_name.is_empty() && paths_equal(Path::new(&item.parsing_name), path)
        })
        .cloned()
        .ok_or_else(|| PlatformError::Shell {
            hresult: 0,
            message: "Shell result is not visible on the desktop".into(),
        })
}

pub(super) fn delete_items(item_ids: &[ItemId]) -> Result<(), PlatformError> {
    if item_ids.is_empty() {
        return Ok(());
    }
    let _com = ComGuard::enter()?;
    // SAFETY: COM is initialized on this STA thread.
    let operation: IFileOperation = unsafe {
        CoCreateInstance(
            &FileOperation,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
    }
    .map_err(|error| map_shell_error("create IFileOperation", error))?;
    let mut results = Vec::new();
    // SAFETY: Every PIDL is validated before any item is queued, and the
    // operation flags request recycling with a warning before permanent deletion.
    unsafe {
        operation
            .SetOperationFlags(DELETE_FLAGS)
            .map_err(|error| map_shell_error("set delete flags", error))?;
        for item_id in item_ids {
            let pidl = OwnedPidl::decode(item_id)?;
            let item: IShellItem = SHCreateItemFromIDList(pidl.as_ptr())
                .map_err(|error| map_shell_error("resolve item for delete", error))?;
            let result = ComObject::new(OperationResult::default());
            operation
                .DeleteItem(&item, &result.to_interface::<IFileOperationProgressSink>())
                .map_err(|error| map_shell_error("queue delete", error))?;
            results.push(result);
        }
        operation
            .PerformOperations()
            .map_err(|error| map_shell_error("perform delete", error))?;
        let aborted = operation
            .GetAnyOperationsAborted()
            .map_err(|error| map_shell_error("check delete result", error))?;
        if aborted.as_bool() {
            return Err(PlatformError::UserCancelled);
        }
    }
    for result in results {
        result.get().take()?;
    }
    Ok(())
}

pub(super) fn import_external_paths(paths: &[PathBuf]) -> Result<Vec<ItemId>, PlatformError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    for path in paths {
        if !path.is_absolute() {
            return Err(PlatformError::InvalidInput(format!(
                "dropped path must be absolute: {}",
                path.display()
            )));
        }
        if !path.exists() {
            return Err(PlatformError::InvalidInput(format!(
                "dropped path does not exist: {}",
                path.display()
            )));
        }
    }

    let _com = ComGuard::enter()?;
    let desktop_path = desktop_directory()?;
    let before = enumerate_desktop_items()?;
    let mut result = Vec::new();
    let mut to_copy = Vec::new();

    for path in paths {
        if let Ok(item) = resolve_result(&before, path) {
            push_unique(&mut result, item.id);
        } else if is_inside_directory(path, &desktop_path) {
            return Err(PlatformError::ItemNotFound(
                "桌面项目尚未刷新，请稍后重试".into(),
            ));
        } else if !to_copy.contains(path) {
            to_copy.push(path.clone());
        }
    }

    let mut copied = Vec::new();
    if !to_copy.is_empty() {
        let desktop_wide = wide_null(desktop_path.as_os_str());
        let desktop_item: IShellItem = unsafe {
            SHCreateItemFromParsingName(PCWSTR(desktop_wide.as_ptr()), None::<&IBindCtx>)
        }
        .map_err(|error| map_shell_error("resolve desktop folder", error))?;
        let operation: IFileOperation = unsafe {
            CoCreateInstance(
                &FileOperation,
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
        }
        .map_err(|error| map_shell_error("create import IFileOperation", error))?;
        unsafe {
            operation
                .SetOperationFlags(COPY_FLAGS)
                .map_err(|error| map_shell_error("set import flags", error))?;
            for path in &to_copy {
                let source_wide = wide_null(path.as_os_str());
                let source: IShellItem =
                    SHCreateItemFromParsingName(PCWSTR(source_wide.as_ptr()), None::<&IBindCtx>)
                        .map_err(|error| map_shell_error("resolve dropped path", error))?;
                let progress = ComObject::new(OperationResult::default());
                operation
                    .CopyItem(
                        &source,
                        &desktop_item,
                        PCWSTR::null(),
                        &progress.to_interface::<IFileOperationProgressSink>(),
                    )
                    .map_err(|error| map_shell_error("queue dropped file copy", error))?;
                copied.push(progress);
            }
            operation
                .PerformOperations()
                .map_err(|error| map_shell_error("copy dropped files", error))?;
            let aborted = operation
                .GetAnyOperationsAborted()
                .map_err(|error| map_shell_error("check import result", error))?;
            if aborted.as_bool() {
                return Err(PlatformError::UserCancelled);
            }
        }
    }

    if !copied.is_empty() {
        let after = enumerate_desktop_items()?;
        for progress in copied {
            let path = progress.get().take()?;
            push_unique(&mut result, resolve_result(&after, Path::new(&path))?.id);
        }
    }
    Ok(result)
}

fn desktop_directory() -> Result<PathBuf, PlatformError> {
    // SAFETY: `FOLDERID_Desktop` is a valid known-folder identifier and the
    // returned PWSTR is allocated by the Shell with CoTaskMemAlloc.
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }
        .map_err(|error| map_shell_error("resolve desktop directory", error))?;
    let text = unsafe { take_pwstr(raw) };
    if text.trim().is_empty() {
        return Err(PlatformError::DesktopUnavailable(
            "desktop directory is empty".to_owned(),
        ));
    }
    Ok(PathBuf::from(text))
}

fn wide_null(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn is_inside_directory(path: &Path, directory: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    paths_equal(parent, directory)
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    normalize_path_text(left).eq_ignore_ascii_case(&normalize_path_text(right))
}

fn normalize_path_text(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    text.strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .trim_end_matches('\\')
        .to_owned()
}

fn push_unique(items: &mut Vec<ItemId>, item_id: ItemId) {
    if !items.iter().any(|existing| existing == &item_id) {
        items.push(item_id);
    }
}

fn map_shell_error(operation: &str, error: windows::core::Error) -> PlatformError {
    let code = error.code();
    if code == windows_core::HRESULT::from_win32(1223) {
        return PlatformError::UserCancelled;
    }
    if code == E_ACCESSDENIED {
        return PlatformError::AccessDenied(format!("{operation}: {error}"));
    }
    let win32 = code.0 as u32 & 0xffff;
    if win32 == 2 || win32 == 3 {
        return PlatformError::ItemNotFound(format!("{operation}: {error}"));
    }
    shell_error(operation, error)
}
