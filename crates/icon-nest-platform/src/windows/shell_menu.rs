//! Shell-owned desktop and selection menus on the overlay's window thread.
use super::{
    com::ComGuard,
    desktop_window::raw_to_hwnd,
    shell_items::{OwnedPidl, shell_error},
};
use crate::PlatformError;
use raw_window_handle::RawWindowHandle;
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance, IServiceProvider},
        Variant::VARIANT,
    },
    UI::{
        Shell::{
            CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_NORMAL, CMINVOKECOMMANDINFO, GCS_VERBW,
            IContextMenu, IContextMenu2, IContextMenu3, IShellBrowser, IShellWindows,
            SHGetDesktopFolder, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP,
            SWFO_NEEDDISPATCH, ShellWindows,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, MF_SEPARATOR,
            MF_STRING, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_DRAWITEM,
            WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
        },
    },
};
use windows::core::{Interface, PCSTR, PCWSTR, PSTR, Result, w};

const FIRST: u32 = 1;
const LAST: u32 = 0x6fff;
const EXTRA: u32 = LAST + 1;

#[derive(Debug, PartialEq, Eq)]
pub enum ShellMenuResult {
    Cancelled,
    Invoked,
    Rename,
    DesktopSettings,
    RemoveFromFence,
}

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: TrackPopupMenu borrows this menu, ownership stays here.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<(HWND,IContextMenu)>> = const { RefCell::new(None) };
}

// Lazy submenus and owner-drawn extensions send messages to the popup owner.
pub(super) fn forward(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) || (matches!(msg, WM_DRAWITEM | WM_MEASUREITEM) && wp.0 != 0)
    {
        return None;
    }
    let (owner, menu) = ACTIVE.with_borrow(Clone::clone)?;
    if owner != hwnd {
        return None;
    }
    // SAFETY: Forward only original menu messages, synchronously, on the STA.
    unsafe {
        if let Ok(handler) = menu.cast::<IContextMenu3>() {
            let mut value = LRESULT(0);
            handler.HandleMenuMsg2(msg, wp, lp, Some(&mut value)).ok()?;
            return Some(value);
        }
        if msg != WM_MENUCHAR {
            menu.cast::<IContextMenu2>()
                .ok()?
                .HandleMenuMsg(msg, wp, lp)
                .ok()?;
            return Some(LRESULT(0));
        }
    }
    None
}

fn background() -> Result<IContextMenu> {
    // SAFETY: Resolve Explorer's desktop view in this COM apartment.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let empty = VARIANT::default();
        let mut handle = 0;
        let dispatch =
            windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)?;
        let services = dispatch.cast::<IServiceProvider>()?;
        let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
        browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)
    }
}

fn populate(owner: HWND, ids: &[OwnedPidl], extended: bool) -> Result<(IContextMenu, Popup)> {
    // SAFETY: Desktop enumeration yields child PIDLs relative to the root.
    // Keep the owning allocations alive until InvokeCommand returns.
    unsafe {
        let desktop = SHGetDesktopFolder()?;
        let mut flags = if extended {
            CMF_EXTENDEDVERBS
        } else {
            CMF_NORMAL
        };
        let query = |menu: IContextMenu, flags| {
            let popup = Popup(CreatePopupMenu()?);
            menu.QueryContextMenu(popup.0, 0, FIRST, LAST, flags).ok()?;
            Ok((menu, popup))
        };
        if ids.is_empty() {
            return background()
                .and_then(|menu| query(menu, flags))
                .or_else(|_| query(desktop.CreateViewObject(owner)?, flags));
        }
        if ids.len() == 1 {
            flags |= CMF_CANRENAME;
        }
        let children: Vec<_> = ids.iter().map(OwnedPidl::as_ptr).collect();
        query(desktop.GetUIObjectOf(owner, &children, None)?, flags)
    }
}

pub fn show_shell_menu(
    window: RawWindowHandle,
    ids: &[String],
    allow_remove: bool,
    extended: bool,
) -> std::result::Result<ShellMenuResult, PlatformError> {
    let owner = raw_to_hwnd(window)?;
    let _com = ComGuard::enter()?;
    let pidls = ids
        .iter()
        .map(|id| OwnedPidl::decode(id))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let (menu, popup) =
        populate(owner, &pidls, extended).map_err(|e| shell_error("Shell context menu", e))?;
    // SAFETY: GPUI has released mouse capture and its entity borrow. The
    // overlay's session subclass handles extension callbacks during tracking.
    unsafe {
        let extra = if ids.is_empty() {
            Some((w!("Icon Nest…"), ShellMenuResult::DesktopSettings))
        } else if allow_remove {
            Some((w!("Icon Nest · 移出分区"), ShellMenuResult::RemoveFromFence))
        } else {
            None
        };
        if let Some((label, _)) = &extra {
            let _ = AppendMenuW(popup.0, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(popup.0, MF_STRING, EXTRA as usize, *label);
        }
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).map_err(|e| shell_error("GetCursorPos", e))?;
        let previous = ACTIVE.replace(Some((owner, menu.clone())));
        let command = TrackPopupMenu(
            popup.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            owner,
            None,
        )
        .0 as u32;
        ACTIVE.replace(previous);
        if command == EXTRA
            && let Some((_, action)) = extra
        {
            return Ok(action);
        }
        if !(FIRST..=LAST).contains(&command) {
            return Ok(ShellMenuResult::Cancelled);
        }
        let offset = (command - FIRST) as usize;
        // Rename requires an in-place editor supplied by the view.
        let mut verb = [0u16; 128];
        if ids.len() == 1
            && menu
                .GetCommandString(
                    offset,
                    GCS_VERBW,
                    None,
                    PSTR(verb.as_mut_ptr().cast()),
                    verb.len() as u32,
                )
                .is_ok()
            && String::from_utf16_lossy(verb.split(|c| *c == 0).next().unwrap_or_default())
                .eq_ignore_ascii_case("rename")
        {
            return Ok(ShellMenuResult::Rename);
        }
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: owner,
            lpVerb: PCSTR(offset as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        menu.InvokeCommand(&info)
            .map_err(|e| shell_error("Shell InvokeCommand", e))?;
        Ok(ShellMenuResult::Invoked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::{
        Shell::{
            FOLDERID_ComputerFolder, FOLDERID_RecycleBinFolder, ILFree, SHGetKnownFolderIDList,
        },
        WindowsAndMessaging::{GetMenuItemCount, GetMenuStringW, MF_BYPOSITION},
    };
    #[test]
    fn shell_populates_virtual_desktop_menus_without_invoking_commands() {
        let _com = ComGuard::enter().unwrap();
        // SAFETY: Copy and release each Shell PIDL, query only, never invoke.
        unsafe {
            for folder in [FOLDERID_RecycleBinFolder, FOLDERID_ComputerFolder] {
                let raw = SHGetKnownFolderIDList(&folder, 0, None).unwrap();
                let id = super::super::shell_items::serialize_pidl(raw).unwrap();
                ILFree(Some(raw));
                let (_menu, popup) =
                    populate(HWND::default(), &[OwnedPidl::decode(&id).unwrap()], false).unwrap();
                let count = GetMenuItemCount(Some(popup.0));
                assert!(count > 0);
                let labels: Vec<_> = (0..count)
                    .map(|row| {
                        let mut name = [0u16; 128];
                        let len =
                            GetMenuStringW(popup.0, row as u32, Some(&mut name), MF_BYPOSITION);
                        String::from_utf16_lossy(&name[..len as usize]).replace('&', "")
                    })
                    .collect();
                println!("Desktop folder {folder:?} menu: {labels:?}");
            }
        }
    }
}
