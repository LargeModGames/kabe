//! The icon of a window, from the icon resource of the running program.

#![allow(unsafe_code)]

use std::num::NonZeroIsize;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON,
    SM_CXSMICON, SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

/// Gives a window icon 1 of this program: the small one for its title bar, the big one for
/// the taskbar.
pub fn show(window: NonZeroIsize) {
    let hwnd = HWND(window.get() as _);
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let side = GetSystemMetrics(metric);
            // A shared icon stays tied to its resource, so the taskbar can take another size
            // of it from there.
            let icon = LoadImageW(
                Some(module.into()),
                PCWSTR(1 as _),
                IMAGE_ICON,
                side,
                side,
                LR_SHARED,
            );
            if let Ok(icon) = icon {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}
