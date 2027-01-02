//! Leaves the word "Grab" out of the title bar, which Windows still draws. The
//! window keeps its title for the taskbar, Alt+Tab and screen readers.
//! https://learn.microsoft.com/en-us/windows/win32/api/uxtheme/nf-uxtheme-setwindowthemeattribute
//! https://learn.microsoft.com/en-us/windows/win32/controls/wtnca
//!
//! Neither Tauri nor Rust's library can ask this, so this file calls Windows
//! itself. The values and layout are those of Microsoft's bindings,
//! windows-sys 0.61.
#![allow(unsafe_code)]

use std::ffi::c_void;

use tauri::WebviewWindow;

const NONCLIENT: i32 = 1;
const NO_CAPTION: u32 = 0x1;

#[repr(C)]
struct Options {
    flags: u32,
    /// Which of the flags to change.
    mask: u32,
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    fn SetWindowThemeAttribute(
        window: *mut c_void,
        attribute: i32,
        value: *const c_void,
        size: u32,
    ) -> i32;
}

/// If Windows refuses, the word stays, which harms nothing.
pub fn hide_text(window: &WebviewWindow) {
    let Ok(handle) = window.hwnd() else {
        return;
    };
    let options = Options {
        flags: NO_CAPTION,
        mask: NO_CAPTION,
    };
    // SAFETY: the handle is of a window that exists, and `options` is the type
    // this attribute takes, of the size given. Windows copies it before
    // returning.
    let result = unsafe {
        SetWindowThemeAttribute(
            handle.0,
            NONCLIENT,
            (&raw const options).cast(),
            size_of::<Options>() as u32,
        )
    };
    if result < 0 {
        eprintln!("could not leave the name out of the title bar: {result:#x}");
    }
}
