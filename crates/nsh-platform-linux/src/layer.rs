//! FORK PATCH: #1 (see `PATCHES.md`). Wayland layer-shell for full-screen
//! windows above the dock.
//!
//! GTK 4 has no API for a window that covers panels and docks: a window
//! with `level: "aboveDock"` that is full screen is mapped as a plain
//! `xdg_toplevel`, which a Wayland compositor stacks under the bars and
//! which can only span the monitor the compositor picks. Compositors that
//! implement `zwlr_layer_shell_v1` (Hyprland, Sway, KDE, niri, COSMIC) can
//! place a surface on their `overlay` layer, over everything, anchored to
//! every edge of one monitor, with an exclusive keyboard grab. That is
//! what a screenshot region picker, a lock-style cover or a presenter's
//! spotlight needs, one window per monitor (`display` picks it).
//!
//! The rule, in [`wants`]: a window that opens full screen at level
//! `aboveDock` becomes a layer surface when the compositor offers the
//! protocol. Anywhere else (X11, GNOME, a build without the library) it is
//! the full-screen window it always was, so an app needs no branch of its
//! own. HUDs ([`WindowKind::Overlay`](nsh_core::desktop::WindowKind) at
//! their normal size) are not full screen and stay as they are.
//!
//! The library is `gtk4-layer-shell`, linked when the crate's
//! `layer-shell` feature is on and `pkg-config` finds it (`build.rs`):
//! it must precede `libwayland-client` in the link order, which rules out
//! loading it at run time. Without it [`supported`] is false.

use nsh_core::desktop::{WindowAttributes, WindowLevel, WindowMode};

/// The CSS class of a window made a layer surface by [`cover`].
const COVER_CLASS: &str = "nsh-layer-cover";

/// Whether `window` is a layer surface made by [`cover`]: the compositor sizes it.
pub(crate) fn is_cover(window: &gtk4::Window) -> bool {
    use gtk4::prelude::WidgetExt;
    window.has_css_class(COVER_CLASS)
}

/// Whether a window opening with these attributes and `mode` should be a
/// layer surface: full screen, above the dock.
pub(crate) fn wants(attributes: &WindowAttributes, mode: WindowMode) -> bool {
    mode == WindowMode::FullScreen && attributes.level == Some(WindowLevel::AboveDock)
}

/// Whether the keyboard is grabbed for the window: it is unless the window
/// says it is not focusable.
pub(crate) fn takes_keyboard(attributes: &WindowAttributes) -> bool {
    attributes.focusable != Some(false)
}

#[cfg(has_gtk4_layer_shell)]
mod ffi {
    use std::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        pub(super) fn gtk_layer_is_supported() -> c_int;
        pub(super) fn gtk_layer_init_for_window(window: *mut c_void);
        pub(super) fn gtk_layer_set_namespace(window: *mut c_void, name_space: *const c_char);
        pub(super) fn gtk_layer_set_layer(window: *mut c_void, layer: c_int);
        pub(super) fn gtk_layer_set_monitor(window: *mut c_void, monitor: *mut c_void);
        pub(super) fn gtk_layer_set_anchor(window: *mut c_void, edge: c_int, anchor: c_int);
        pub(super) fn gtk_layer_set_exclusive_zone(window: *mut c_void, zone: c_int);
        pub(super) fn gtk_layer_set_keyboard_mode(window: *mut c_void, mode: c_int);
    }
}

/// Whether the library is linked and the compositor has `zwlr_layer_shell_v1`.
/// Needs GDK initialized (the main thread, a display open).
pub(crate) fn supported() -> bool {
    #[cfg(has_gtk4_layer_shell)]
    {
        // SAFETY: a pure query once GDK is initialized, which every window
        // open on the main thread guarantees.
        unsafe { ffi::gtk_layer_is_supported() != 0 }
    }
    #[cfg(not(has_gtk4_layer_shell))]
    {
        false
    }
}

/// Makes the not yet realized `window` a layer surface on the overlay
/// layer: anchored to all four edges of `monitor` (the compositor's choice
/// when `None`), no exclusive zone claimed (`-1`: it covers panels instead
/// of making room), keyboard exclusive when `keyboard`.
///
/// Call only when [`supported`]; must run before the window is shown.
#[cfg_attr(not(has_gtk4_layer_shell), allow(unused_variables))]
pub(crate) fn cover(window: &gtk4::Window, monitor: Option<&gtk4::gdk::Monitor>, keyboard: bool) {
    #[cfg(has_gtk4_layer_shell)]
    {
        use gtk4::{
            glib::translate::ToGlibPtr,
            prelude::{GtkWindowExt, WidgetExt},
        };
        const LAYER_OVERLAY: i32 = 3;
        const KEYBOARD_NONE: i32 = 0;
        const KEYBOARD_EXCLUSIVE: i32 = 1;
        // The order of `GtkLayerShellEdge`: left, right, top, bottom.
        const EDGES: [i32; 4] = [0, 1, 2, 3];
        let w: *mut gtk4::ffi::GtkWindow = window.to_glib_none().0;
        let w = w.cast::<std::ffi::c_void>();
        let name = c"nsh-overlay";
        // Anchored to opposite edges the compositor sizes the surface, but only
        // when the window asks for no size of its own (GTK's 0 is its natural one).
        window.set_default_size(0, 0);
        // A window that cannot be resized stays at its natural size.
        window.set_resizable(true);
        window.add_css_class(COVER_CLASS);
        // SAFETY: `w` is a live `GtkWindow` that is not yet realized, and
        // `name` is NUL-terminated and copied by the library.
        unsafe {
            ffi::gtk_layer_init_for_window(w);
            ffi::gtk_layer_set_namespace(w, name.as_ptr());
            ffi::gtk_layer_set_layer(w, LAYER_OVERLAY);
            if let Some(monitor) = monitor {
                let m: *mut gtk4::gdk::ffi::GdkMonitor = monitor.to_glib_none().0;
                ffi::gtk_layer_set_monitor(w, m.cast());
            }
            for edge in EDGES {
                ffi::gtk_layer_set_anchor(w, edge, 1);
            }
            ffi::gtk_layer_set_exclusive_zone(w, -1);
            ffi::gtk_layer_set_keyboard_mode(
                w,
                if keyboard {
                    KEYBOARD_EXCLUSIVE
                } else {
                    KEYBOARD_NONE
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::desktop::WindowKind;

    use super::*;

    #[test]
    fn full_screen_above_the_dock_is_a_cover() {
        let mut a = WindowAttributes::for_kind(WindowKind::Panel);
        a.level = Some(WindowLevel::AboveDock);
        assert!(wants(&a, WindowMode::FullScreen));
    }

    #[test]
    fn other_windows_are_left_alone() {
        let mut a = WindowAttributes::for_kind(WindowKind::Panel);
        a.level = Some(WindowLevel::AboveDock);
        // Not full screen: a HUD at its own size.
        assert!(!wants(&a, WindowMode::Normal));
        assert!(!wants(&a, WindowMode::Maximized));
        // Full screen at a normal level: an ordinary full-screen window.
        let normal = WindowAttributes::for_kind(WindowKind::Normal);
        assert!(!wants(&normal, WindowMode::FullScreen));
        let overlay = WindowAttributes::for_kind(WindowKind::Overlay);
        assert!(!wants(&overlay, WindowMode::Normal));
    }

    #[test]
    fn the_keyboard_is_grabbed_unless_the_window_cannot_focus() {
        let panel = WindowAttributes::for_kind(WindowKind::Panel);
        assert!(takes_keyboard(&panel));
        let overlay = WindowAttributes::for_kind(WindowKind::Overlay);
        assert!(!takes_keyboard(&overlay));
    }

    #[test]
    fn without_the_library_nothing_is_supported() {
        #[cfg(not(has_gtk4_layer_shell))]
        assert!(!supported());
    }
}
