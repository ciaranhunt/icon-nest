//! OLE drag-out from the overlay to Explorer.

use std::ffi::c_void;

use icon_nest_domain::ItemId;
use raw_window_handle::RawWindowHandle;
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK,
};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropSource, IDropSource_Impl,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    ILFindLastID, IPersistFolder2, IShellFolder, SHBindToParent, SHCreateDataObject, SHDoDragDrop,
};
use windows_core::{BOOL, ComObject, HRESULT, Interface as _};

use crate::{DragEffect, DragOutResult, PlatformError};

struct OleGuard;
impl Drop for OleGuard {
    fn drop(&mut self) {
        // SAFETY: Balances the successful OleInitialize on this thread.
        unsafe { windows::Win32::System::Ole::OleUninitialize() };
    }
}
use super::desktop_window::raw_to_hwnd;
use super::shell_items::OwnedPidl;

#[windows_core::implement(IDropSource)]
struct IconNestDropSource;

impl IDropSource_Impl for IconNestDropSource_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, key_state: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape_pressed.as_bool() {
            DRAGDROP_S_CANCEL
        } else if !key_state.contains(MK_LBUTTON) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

pub(super) fn start_drag_out(
    window: RawWindowHandle,
    item_ids: &[ItemId],
    allowed_effect: DragEffect,
) -> Result<DragOutResult, PlatformError> {
    if item_ids.is_empty() {
        return Ok(DragOutResult {
            effect: DragEffect::CopyOrMove,
            target: None,
        });
    }
    let hwnd = raw_to_hwnd(window)?;
    let pidls: Vec<OwnedPidl> = item_ids
        .iter()
        .map(|item_id| OwnedPidl::decode(item_id))
        .collect::<Result<_, _>>()?;
    // SAFETY: The overlay thread owns the drag and pumps OLE messages.
    unsafe { windows::Win32::System::Ole::OleInitialize(None) }
        .map_err(|error| super::shell_items::shell_error("OleInitialize", error))?;
    let _ole = OleGuard;

    // SAFETY: COM is initialized, every PIDL is valid, and all objects remain
    // alive until `SHDoDragDrop` returns.
    unsafe {
        let parent_folder: IShellFolder = SHBindToParent(pidls[0].as_ptr(), None)
            .map_err(|error| super::shell_items::shell_error("bind parent folder", error))?;
        let persist: IPersistFolder2 = parent_folder
            .cast()
            .map_err(|error| super::shell_items::shell_error("query IPersistFolder2", error))?;
        let parent_pidl = persist
            .GetCurFolder()
            .map_err(|error| super::shell_items::shell_error("get parent PIDL", error))?;
        let children: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> = pidls
            .iter()
            .map(|pidl| ILFindLastID(pidl.as_ptr()).cast_const())
            .collect();
        let data_object = SHCreateDataObject::<_, IDataObject>(
            Some(parent_pidl),
            Some(&children),
            None::<&IDataObject>,
        );
        CoTaskMemFree(Some(parent_pidl.cast::<c_void>()));
        let data_object = data_object
            .map_err(|error| super::shell_items::shell_error("SHCreateDataObject", error))?;
        let drop_source_com = ComObject::new(IconNestDropSource);
        let drop_source = drop_source_com.to_interface::<IDropSource>();
        let allowed = match allowed_effect {
            DragEffect::Copy => DROPEFFECT_COPY,
            DragEffect::Move => DROPEFFECT_MOVE,
            DragEffect::CopyOrMove => DROPEFFECT_COPY | DROPEFFECT_MOVE,
        };
        let effect = SHDoDragDrop(Some(hwnd), &data_object, &drop_source, allowed)
            .map_err(|error| super::shell_items::shell_error("SHDoDragDrop", error))?;
        if effect == DROPEFFECT_NONE {
            return Err(PlatformError::UserCancelled);
        }
        let effect = if effect.contains(DROPEFFECT_MOVE) {
            DragEffect::Move
        } else if effect.contains(DROPEFFECT_COPY) {
            DragEffect::Copy
        } else {
            return Err(PlatformError::NotSupported(
                "Explorer requested an unsupported drag effect".to_owned(),
            ));
        };
        Ok(DragOutResult {
            effect,
            target: None,
        })
    }
}
