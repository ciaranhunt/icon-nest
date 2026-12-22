//! Small COM initialization guard shared by Shell modules.

use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use crate::PlatformError;

/// Keeps an STA initialized for the duration of one Shell operation.
pub(super) struct ComGuard {
    should_uninitialize: bool,
}

impl ComGuard {
    pub(super) fn enter() -> Result<Self, PlatformError> {
        // SAFETY: `CoInitializeEx` accepts a null reserved pointer, and the
        // returned HRESULT determines whether this call owns an uninitialize.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Ok(Self {
                should_uninitialize: false,
            });
        }
        if hr.is_ok() || hr == S_FALSE {
            return Ok(Self {
                should_uninitialize: true,
            });
        }
        Err(PlatformError::Shell {
            hresult: hr.0,
            message: "CoInitializeEx failed".to_owned(),
        })
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: This balances the successful `CoInitializeEx` call made
            // by `ComGuard::enter` on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}
