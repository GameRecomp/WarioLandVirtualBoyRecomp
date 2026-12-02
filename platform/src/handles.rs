// SPDX-License-Identifier: MIT
//! SDL3's window as raw window handles, so wgpu can make its surface on it (SDL draws nothing).
//! Each system names its native window through the window's properties; on Apple systems SDL
//! makes a Metal view, whose layer wgpu presents to.

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use sdl3_sys::everything::*;
use std::ptr::NonNull;

/// The handles, and on Apple systems the Metal view to destroy after the surface.
pub struct Handles {
    pub display: RawDisplayHandle,
    pub window: RawWindowHandle,
    pub metal_view: SDL_MetalView,
}

/// Window flags the surface needs.
pub const WINDOW_FLAGS: SDL_WindowFlags = if cfg!(any(target_os = "macos", target_os = "ios")) {
    SDL_WINDOW_METAL
} else {
    SDL_WindowFlags(0)
};

#[allow(dead_code)]
fn pointer(
    window: *mut SDL_Window,
    name: *const core::ffi::c_char,
) -> Option<NonNull<core::ffi::c_void>> {
    // SAFETY: the window is alive; SDL returns a property of it or null.
    NonNull::new(unsafe {
        SDL_GetPointerProperty(SDL_GetWindowProperties(window), name, std::ptr::null_mut())
    })
}

#[allow(dead_code)]
fn number(window: *mut SDL_Window, name: *const core::ffi::c_char) -> i64 {
    // SAFETY: as above, a number property (0 when missing).
    unsafe { SDL_GetNumberProperty(SDL_GetWindowProperties(window), name, 0) }
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
pub fn get(window: *mut SDL_Window) -> Result<Handles, String> {
    use raw_window_handle::*;
    // SAFETY: SDL returns its driver's static name, or null before video is initialised.
    let driver = unsafe {
        let d = SDL_GetCurrentVideoDriver();
        if d.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(d).to_string_lossy().into_owned()
        }
    };
    let metal_view = std::ptr::null_mut();
    if driver == "wayland" {
        let display =
            pointer(window, SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER).ok_or("no Wayland display")?;
        let surface =
            pointer(window, SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER).ok_or("no Wayland surface")?;
        return Ok(Handles {
            display: WaylandDisplayHandle::new(display).into(),
            window: WaylandWindowHandle::new(surface).into(),
            metal_view,
        });
    }
    if driver == "x11" {
        let display =
            pointer(window, SDL_PROP_WINDOW_X11_DISPLAY_POINTER).ok_or("no X11 display")?;
        let screen = number(window, SDL_PROP_WINDOW_X11_SCREEN_NUMBER) as i32;
        let id = number(window, SDL_PROP_WINDOW_X11_WINDOW_NUMBER);
        return Ok(Handles {
            display: XlibDisplayHandle::new(Some(display), screen).into(),
            window: XlibWindowHandle::new(id as _).into(),
            metal_view,
        });
    }
    Err(format!(
        "the video driver {driver:?} has no window handles for wgpu"
    ))
}

#[cfg(target_os = "windows")]
pub fn get(window: *mut SDL_Window) -> Result<Handles, String> {
    use raw_window_handle::*;
    let hwnd = pointer(window, SDL_PROP_WINDOW_WIN32_HWND_POINTER).ok_or("no HWND")?;
    let mut h = Win32WindowHandle::new(
        std::num::NonZeroIsize::new(hwnd.as_ptr() as isize).ok_or("HWND 0")?,
    );
    h.hinstance = pointer(window, SDL_PROP_WINDOW_WIN32_INSTANCE_POINTER)
        .and_then(|p| std::num::NonZeroIsize::new(p.as_ptr() as isize));
    Ok(Handles {
        display: WindowsDisplayHandle::new().into(),
        window: h.into(),
        metal_view: std::ptr::null_mut(),
    })
}

#[cfg(target_os = "android")]
pub fn get(window: *mut SDL_Window) -> Result<Handles, String> {
    use raw_window_handle::*;
    let native =
        pointer(window, SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER).ok_or("no ANativeWindow")?;
    Ok(Handles {
        display: AndroidDisplayHandle::new().into(),
        window: AndroidNdkWindowHandle::new(native).into(),
        metal_view: std::ptr::null_mut(),
    })
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn get(window: *mut SDL_Window) -> Result<Handles, String> {
    use raw_window_handle::*;
    // SAFETY: the window was made with SDL_WINDOW_METAL; the view lives until Window's Drop
    // destroys it, after the surface.
    let view = unsafe { SDL_Metal_CreateView(window) };
    let ptr = NonNull::new(view).ok_or("SDL_Metal_CreateView failed")?;
    #[cfg(target_os = "macos")]
    let (display, handle) = (
        AppKitDisplayHandle::new().into(),
        AppKitWindowHandle::new(ptr).into(),
    );
    #[cfg(target_os = "ios")]
    let (display, handle) = (
        UiKitDisplayHandle::new().into(),
        UiKitWindowHandle::new(ptr).into(),
    );
    Ok(Handles {
        display,
        window: handle,
        metal_view: view,
    })
}
