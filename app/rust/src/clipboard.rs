//! Windows clipboard for passwords (TECH-PLAN 6): copies are kept out of Win+V history, the cloud
//! clipboard and clipboard monitors, and cleared later only if nothing else was copied since.
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use zeroize::Zeroizing;

/// The clipboard's change counter right after our last copy (0: nothing of ours).
static OURS: AtomicU32 = AtomicU32::new(0);

pub fn copy_private(text: &str) -> anyhow::Result<()> {
    let utf16 = Zeroizing::new(text.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes).collect::<Vec<u8>>());
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            anyhow::bail!("the clipboard is busy, try again");
        }
        EmptyClipboard();
        // Documented formats that keep the copy out of clipboard history, cloud clipboard and monitors.
        let ok = put(CF_UNICODETEXT as u32, &utf16)
            && put(format("ExcludeClipboardContentFromMonitorProcessing"), &[0])
            && put(format("CanIncludeInClipboardHistory"), &0u32.to_ne_bytes())
            && put(format("CanUploadToCloudClipboard"), &0u32.to_ne_bytes());
        if !ok {
            EmptyClipboard(); // never leave a password there without the privacy marks
        }
        CloseClipboard();
        if !ok {
            anyhow::bail!("couldn't copy to the clipboard");
        }
        OURS.store(GetClipboardSequenceNumber(), Ordering::SeqCst);
    }
    Ok(())
}

pub fn clear_if_ours() {
    let ours = OURS.swap(0, Ordering::SeqCst);
    unsafe {
        if ours != 0 && GetClipboardSequenceNumber() == ours && OpenClipboard(std::ptr::null_mut()) != 0 {
            EmptyClipboard();
            CloseClipboard();
        }
    }
}

fn format(name: &str) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

/// Hands `data` to the open clipboard under `format`. On success the system owns the memory.
unsafe fn put(format: u32, data: &[u8]) -> bool {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        GlobalUnlock(h);
        if SetClipboardData(format, h).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable;

    #[test]
    #[ignore = "replaces whatever is on the real clipboard"]
    fn copy_is_private_and_cleared_only_if_unchanged() {
        copy_private("s3cret-password").unwrap();
        unsafe {
            assert_ne!(IsClipboardFormatAvailable(CF_UNICODETEXT as u32), 0);
            assert_ne!(IsClipboardFormatAvailable(format("CanIncludeInClipboardHistory")), 0);
            assert_ne!(IsClipboardFormatAvailable(format("ExcludeClipboardContentFromMonitorProcessing")), 0);
        }
        clear_if_ours();
        assert_eq!(unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT as u32) }, 0);
    }
}
