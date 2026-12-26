//! FORK PATCH: #6 (see `PATCHES.md`). Always-on-top (`WindowLevel`) on Linux.
//!
//! GTK 4 removed `gtk_window_set_keep_above`. On X11 (including Xwayland),
//! setting or clearing EWMH's `_NET_WM_STATE_ABOVE` via a `ClientMessage`
//! to the root window implements `WindowLevel::Floating`, `AboveDock`, and
//! `ScreenSaver` for ordinary windows without linking extra crates (`libX11`
//! and GDK's X11 helpers are looked up at run time, matching `xtest.rs`).
//!
//! On Wayland, `xdg-shell` has no protocol for a normal movable window to
//! request always-on-top; the compositor owns stacking order. Full-screen
//! `aboveDock` overlays remain handled by `layer.rs` (`zwlr_layer_shell_v1`).

use nsh_core::desktop::WindowLevel;
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use std::sync::OnceLock;

/// CSS class recording that the window requests to stay above normal windows.
const ALWAYS_ON_TOP_CLASS: &str = "nsh-always-on-top";

/// CSS class marking that `connect_map` has already been attached to the window.
const HOOK_CLASS: &str = "nsh-level-watched";

/// Whether `level` requests staying above normal windows.
pub(crate) fn is_above(level: WindowLevel) -> bool {
    matches!(
        level,
        WindowLevel::Floating | WindowLevel::AboveDock | WindowLevel::ScreenSaver
    )
}

const CLIENT_MESSAGE: c_int = 33;
const NET_WM_STATE_REMOVE: c_long = 0;
const NET_WM_STATE_ADD: c_long = 1;
const SOURCE_APPLICATION: c_long = 1;
const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;
const SUBSTRUCTURE_REDIRECT_MASK: c_long = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct XClientMessageEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut c_void,
    window: c_ulong,
    message_type: c_ulong,
    format: c_int,
    data: [c_long; 5],
}

#[repr(C)]
union XEvent {
    client: XClientMessageEvent,
    pad: [c_long; 24],
}

fn build_ewmh_event(
    display: *mut c_void,
    window_xid: c_ulong,
    state_atom: c_ulong,
    above_atom: c_ulong,
    above: bool,
) -> XClientMessageEvent {
    XClientMessageEvent {
        type_: CLIENT_MESSAGE,
        serial: 0,
        send_event: 1,
        display,
        window: window_xid,
        message_type: state_atom,
        format: 32,
        data: [
            if above {
                NET_WM_STATE_ADD
            } else {
                NET_WM_STATE_REMOVE
            },
            above_atom as c_long,
            0,
            SOURCE_APPLICATION,
            0,
        ],
    }
}

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_LAZY: c_int = 1;

struct X11Above {
    get_xdisplay: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    surface_xid: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    intern_atom: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong,
    default_root: unsafe extern "C" fn(*mut c_void) -> c_ulong,
    send_event: unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_long, *mut XEvent) -> c_int,
    flush: unsafe extern "C" fn(*mut c_void) -> c_int,
}

// SAFETY: loaded function pointers are process-lifetime symbols from libX11 / libgtk-4.
unsafe impl Send for X11Above {}
unsafe impl Sync for X11Above {}

unsafe fn sym<T>(lib: *mut c_void, name: &std::ffi::CStr) -> Option<T> {
    // SAFETY: caller provides a valid dlopen handle (or null for default scope) and NUL-terminated name.
    let p = unsafe { dlsym(lib, name.as_ptr()) };
    if p.is_null() {
        return None;
    }
    // SAFETY: caller ensures `T` matches the exact C function pointer signature.
    Some(unsafe { std::mem::transmute_copy(&p) })
}

fn x11() -> Option<&'static X11Above> {
    static API: OnceLock<Option<X11Above>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: runtime lookup of GDK X11 helpers and libX11 symbols; returns None if unavailable.
        unsafe {
            let x11 = dlopen(c"libX11.so.6".as_ptr(), RTLD_LAZY);
            if x11.is_null() {
                return None;
            }
            Some(X11Above {
                get_xdisplay: sym(std::ptr::null_mut(), c"gdk_x11_display_get_xdisplay")?,
                surface_xid: sym(std::ptr::null_mut(), c"gdk_x11_surface_get_xid")?,
                intern_atom: sym(x11, c"XInternAtom")?,
                default_root: sym(x11, c"XDefaultRootWindow")?,
                send_event: sym(x11, c"XSendEvent")?,
                flush: sym(x11, c"XFlush")?,
            })
        }
    })
    .as_ref()
}

/// Applies the window's requested `ALWAYS_ON_TOP_CLASS` state to X11 if backed by X11.
fn sync_x11(window: &gtk4::Window) {
    use gtk4::{
        glib::translate::ToGlibPtr,
        prelude::{NativeExt, ObjectExt, SurfaceExt, WidgetExt},
    };
    let Some(surface) = window.surface() else {
        return;
    };
    if surface.display().type_().name() != "GdkX11Display" {
        return;
    }
    let Some(api) = x11() else {
        return;
    };
    let above = window.has_css_class(ALWAYS_ON_TOP_CLASS);
    // SAFETY: `surface` and `display` are live GDK X11 objects on the main thread.
    unsafe {
        let gdk_display: *mut gtk4::gdk::ffi::GdkDisplay = surface.display().to_glib_none().0;
        let gdk_surface: *mut gtk4::gdk::ffi::GdkSurface = surface.to_glib_none().0;
        let xdisplay = (api.get_xdisplay)(gdk_display.cast());
        let xid = (api.surface_xid)(gdk_surface.cast());
        if xdisplay.is_null() || xid == 0 {
            return;
        }
        let state_atom = (api.intern_atom)(xdisplay, c"_NET_WM_STATE".as_ptr(), 0);
        let above_atom = (api.intern_atom)(xdisplay, c"_NET_WM_STATE_ABOVE".as_ptr(), 0);
        if state_atom == 0 || above_atom == 0 {
            return;
        }
        let root = (api.default_root)(xdisplay);
        let mut event = XEvent {
            client: build_ewmh_event(xdisplay, xid, state_atom, above_atom, above),
        };
        (api.send_event)(
            xdisplay,
            root,
            0,
            SUBSTRUCTURE_REDIRECT_MASK | SUBSTRUCTURE_NOTIFY_MASK,
            &mut event,
        );
        (api.flush)(xdisplay);
    }
}

/// Applies `level` to a normal `gtk4::Window`.
///
/// On X11 this toggles EWMH `_NET_WM_STATE_ABOVE` immediately if mapped and
/// re-applies on map so windows configured before first show float on open.
/// On Wayland, `xdg-shell` offers no protocol for normal always-on-top windows.
pub(crate) fn set_level(window: &gtk4::Window, level: WindowLevel) {
    use gtk4::prelude::{Cast, WidgetExt};
    let above = is_above(level);
    if above {
        window.add_css_class(ALWAYS_ON_TOP_CLASS);
    } else {
        window.remove_css_class(ALWAYS_ON_TOP_CLASS);
    }
    if !window.has_css_class(HOOK_CLASS) {
        window.add_css_class(HOOK_CLASS);
        window.connect_map(|w| {
            if let Some(win) = w.downcast_ref::<gtk4::Window>() {
                sync_x11(win);
            }
        });
    }
    sync_x11(window);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_above_dock_and_screensaver_request_above() {
        assert!(is_above(WindowLevel::Floating));
        assert!(is_above(WindowLevel::AboveDock));
        assert!(is_above(WindowLevel::ScreenSaver));
        assert!(!is_above(WindowLevel::Normal));
        assert!(!is_above(WindowLevel::DesktopIcon));
    }

    #[test]
    fn ewmh_client_message_matches_spec_and_xevent_size() {
        assert_eq!(std::mem::size_of::<XEvent>(), 24 * std::mem::size_of::<c_long>());
        let add = build_ewmh_event(std::ptr::null_mut(), 42, 100, 200, true);
        assert_eq!(add.type_, 33);
        assert_eq!(add.send_event, 1);
        assert_eq!(add.window, 42);
        assert_eq!(add.message_type, 100);
        assert_eq!(add.format, 32);
        assert_eq!(add.data, [1, 200, 0, 1, 0]);

        let remove = build_ewmh_event(std::ptr::null_mut(), 42, 100, 200, false);
        assert_eq!(remove.data, [0, 200, 0, 1, 0]);
    }
}
