//! Windows: hides this app's window from screen captures (FEATURES: screenshots are blocked
//! everywhere except the Images tab). Captures then show the window black.
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowThreadProcessId, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

pub fn set_capture_allowed(allowed: bool) {
    unsafe {
        EnumWindows(Some(each), allowed as LPARAM);
    }
}

/// Applies the setting to this process's Flutter runner window (the class the Windows runner registers).
unsafe extern "system" fn each(hwnd: HWND, allowed: LPARAM) -> windows_sys::core::BOOL {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if pid == GetCurrentProcessId() && String::from_utf16_lossy(&class[..n]) == "FLUTTER_RUNNER_WIN32_WINDOW" {
            SetWindowDisplayAffinity(hwnd, if allowed != 0 { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE });
        }
        1 // keep going
    }
}
