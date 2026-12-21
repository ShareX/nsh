# Our patches on nsh

Base: upstream `v0.10.1` (`b799cb02b`). The product
(`ShareX/ShareX-Canary`) builds branch `sharex-nsh` (or `fork/v0.10.1`) of `ShareX/nsh` at the pinned commit.
Check this list against the branch: `git log --no-merges v0.10.1..HEAD`.

| # | Where | What was wrong | Our issue | Commits | Upstream |
|---|---|---|---|---|---|
| 1 | `nsh-platform-linux` (Wayland) | A full-screen window above the dock was an ordinary `xdg_toplevel`: under panels and docks, no exclusive keyboard, one monitor of the compositor's choosing. | ShareX-Lite SXLIP003 (region capture overlay on Hyprland) | c2e772205, 0200ab87e, 42f6ee5de, a590b7785 | not proposed: Linux/Wayland-only and links a C library behind a cargo feature, which CONTRIBUTING.md excludes ("features only some platforms can support") |
| 2 | `nsh-core`, all platform crates | `desktop::Key` had no Print Screen, so a shortcut on it could not be parsed or given a portal trigger, and a global shortcut on Print never registered. | ShareX-Lite hotkeys | dropped on `v0.10.1` | Merged upstream as 03f4289ec (https://github.com/longbridge/nsh/pull/6280, 16 Dec 2026), included in `v0.10.1`. |
| 3 | `nsh-platform-linux` (Hyprland) | `xdg-desktop-portal-hyprland` takes `BindShortcuts` but binds no key: Hyprland fires a portal shortcut only for a key bound to its `global` dispatcher in the config. | ShareX-Lite hotkeys | bdda8d37a, bebf467ac | not proposed: Hyprland-specific glue over its IPC socket |
| 4 | `nsh-core`, linux/macos/windows canvas | `Painter::draw_image` took only a URI, so a canvas could not composite an in-memory `ImageSrc::rgba`: its key reached the loader without the bytes. | ShareX-Lite region magnifier | 865572f4c, style 30293ab51 | not proposed yet (see Details: why no PR was opened) |
| 5 | `Cargo.toml`, `nsh-gpu` | `wasm-bindgen = "=0.2.129"` conflicted with `russh-sftp 4.0.0` (`wasm-bindgen-futures ^0.4.80` -> `=0.2.130`) in `ShareX-Canary`. | ShareX-Canary#2009 | 50dcdde32 | drop once upstream bumps `wasm-bindgen` to `0.2.130+` |
| 6 | `nsh-platform-linux` (X11) | `WindowLevel::Floating` / `AboveDock` / `ScreenSaver` were ignored for normal GTK 4 windows (always-on-top was a no-op). | ShareX-Canary always-on-top | this commit | not proposed yet: X11 runtime `dlopen` (`libX11.so.6`) EWMH `_NET_WM_STATE_ABOVE`; Wayland `xdg-shell` has no normal-window always-on-top protocol |
| 7 | `nsh-platform-linux` (Hyprland) | Tray menu clicks carry no XDG activation token, so GTK could show a window without focusing it or switching workspaces. | ShareX-Canary tray menu focus | ad2220ab0 | not proposed: Hyprland-specific IPC, like #3 |
| 8 | `nsh-platform-linux` | `run_app` always realized a surfaceless GPU renderer on startup even when starting hidden in the tray (`-silent`), holding Vulkan/GL device memory while idle with zero windows open. | ShareX-Canary silent idle RAM | this commit | candidate once measured across desktop backends |

Version suffix: `0.10.1+sharex.1`.

## Details

### 1. Wayland layer-shell cover for full-screen `aboveDock` windows

Before: `level` is ignored on GTK 4, so a full-screen region-capture overlay sat under
the bar and could not take one window per monitor with a keyboard grab.
Now: a window that opens full screen at level `aboveDock` becomes a
`zwlr_layer_shell_v1` surface on the overlay layer, anchored to every edge of its
`display` (the monitor it names), exclusive zone -1, exclusive keyboard unless
`focusable: false`. HUD overlays (not full screen) are unchanged.
Decision: `gtk4-layer-shell` must precede `libwayland-client` in the link order, so it
cannot be `dlopen`ed once GTK is up. It is linked behind the cargo feature
`layer-shell` and only when `pkg-config` finds it (`build.rs`); otherwise, and where the
compositor lacks the protocol (X11, GNOME), the window stays the full-screen window it
was. Files: new `src/layer.rs`, `build.rs`; marked edits in `window.rs`, `lib.rs`,
`Cargo.toml`. Tests: the rule (`layer::tests`). Runtime on Hyprland is checked in the
product (see its report); not checked on Sway/KDE.
Fixes after runtime testing on Hyprland: a cover must stay resizable and have no
fixed size request, or GTK pins it to 200x200 instead of letting the compositor size it
(`layer::cover`, `is_cover`, `apply`, `size_request`). Verified on Hyprland 0.57.2 (one
monitor, scale 1.25): the surface is on the overlay layer at the full 3072x1728, above
the bar. Multi-monitor placement (`gtk_layer_set_monitor`) is not verified on real
hardware.
Watch on upgrade: `window.rs` open path (`FORK PATCH: #1`).

### 2. `Key::PrintScreen`

Cause: `crates/nsh-core/src/desktop.rs` `Key` (no Print Screen variant), so
`Key::parse("print")` failed and `chrome::accelerator` / `global_shortcut::trigger`
could not name a trigger. Adds the variant, names `print`/`printscreen`/`prtsc`,
GTK/portal keysym `Print`, Windows `VK_SNAPSHOT`, macOS F13 (key code 105) and
`NSPrintScreenFunctionKey`, GPUI chrome. Tests: `desktop::tests` (parse, label),
`global_shortcut::tests::print_screen_has_a_trigger_the_portal_binds`.
Windows, macOS and GPUI edits are not compiled on Linux.

### 3. Hyprland `global` binds for portal shortcuts

New `src/hyprland_global.rs`, called from `global_shortcut.rs` after the portal binds.
Writes `hl.bind(chord, hl.dsp.global("<app id>:<id>"))` (Hyprland 0.55+, Lua) or
`keyword bindd` over `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`,
refuses chords other binds hold, replaces binds left by an earlier run (description
marker `[nsh:<app id> pid=<pid>]`; also those of any nsh app whose pid is gone), removes them when the set changes or empties.
Tests: chord text, conflict/left-behind classification, no-op off Hyprland.
The app still needs `<app id>.desktop` in an applications directory: xdg-desktop-portal
1.22 refuses sessions for an app it has no entry for (`global_shortcut.rs` warns).

### 4. A canvas draws an in-memory `ImageSrc`

Cause: `CanvasImage` (`nsh-core/src/canvas.rs`) held only a URI, and the backends
loaded it with `ImageSource { data: None }`. `ImageSrc::rgba` (`element/asset.rs`)
names its buffer by a key such as `data:image/png;nsh-key=<hex>` and attaches the
bytes, which only an `Image` element handed to the loader.
Now: `CanvasImage.data: Option<ImageData>`, new `Painter::draw_image_src` and
`draw_image_part_src` (new file `element/painter_image.rs`), and the Linux
(`load_bitmap_data`), macOS (`image::load_data`) and Windows (`load_bitmap_data`)
canvases pass the bytes to the loader. `check_canvas_images` needs no change: a
key is own media and only `uri` is rewritten. The per-view image map is keyed by
the URI and kept while a drawing names it, so recording the same `ImageSrc` in every
frame loads and uploads once. A plain `ImageSrc` draws as its URI does.
Every `CanvasImage { uri, .. }` literal gained `data: None` (grep `CanvasImage {`).
Tests: `painter_image::tests`, `core::tests::a_canvas_keeps_the_pixels_of_an_in_memory_image_under_a_grant`,
Linux `canvas::tests::a_canvas_draws_an_in_memory_image_from_its_pixels`.
Not done: offscreen renders (`renderCanvas`) of a drawing with an in-memory image, and
the iOS, Android, web and GPUI backends, which still fetch the key (the load fails
with a warning, nothing is drawn): they never receive such a drawing from the product.
Upstream: no PR opened. CONTRIBUTING.md rejects an API that does nothing on some platforms, and
this draws only on Linux, macOS and Windows: iOS, Android, web and GPUI still fetch the key, and
there is no Android NDK or iOS simulator here to wire and test them (a cross `cargo check` of
nsh-platform-android fails at the C toolchain). Adding `data` to the exhaustive public
`CanvasImage` is also a breaking change that needs `## Breaking Changes`. Revisit when those
backends can be built and driven.
Related gap, not proposed: `ImageSrc::rgba` has no partial update (`asset.rs`).
`draw_image_part_src` over a cached buffer covers dirty sub-rects, so a patch for it
would be new API for no need.
Watch on upgrade: `CanvasImage` literals and the canvas `set` of each backend (`FORK PATCH: #4`).

### 6. Always-on-top (`WindowLevel`) on Linux/X11

Before: GTK 4 removed `gtk_window_set_keep_above`, so `window.rs` `apply()` ignored
`diff.level` for every non-layer-shell window. Always-on-top (`WindowLevel::Floating`)
was a no-op on Linux.
Now: new `src/level.rs` marks `Floating`, `AboveDock`, and `ScreenSaver` with
`nsh-always-on-top`, hooks `connect_map` once per window, and on `GdkX11Display`
(X11 and Xwayland) sends EWMH `_NET_WM_STATE` (`ADD` / `REMOVE` `_NET_WM_STATE_ABOVE`)
to the root window via runtime-resolved `libX11.so.6` and GDK X11 helpers (no new
Cargo dependencies). Wayland `xdg-shell` offers no protocol for normal movable windows
to request always-on-top, so Wayland remains a clean no-op (full-screen `aboveDock`
covers remain handled by patch #1).
Files: new `src/level.rs`; marked edits in `lib.rs`, `window.rs`.
Tests: `level::tests::floating_above_dock_and_screensaver_request_above`,
`level::tests::ewmh_client_message_matches_spec_and_xevent_size`. Runtime X11 window
stacking was not exercised in this headless run.
Watch on upgrade: `window.rs` `apply()` (`FORK PATCH: #6`).

### 7. Hyprland window focus after tray menu clicks

The D-Bus tray menu event carries no XDG activation token. After GTK presents a
non-cover window without a token on Hyprland (`hyprland_focus::available()`),
`hyprland_focus.rs` uses patch #3's socket helpers to query mapped clients owned
by this process, require an exact title match when the window has a non-empty
title (falling back to the first mapped client of the PID only when the title is
missing or empty), and dispatch focus by a validated address. It tries
`focuswindow` and falls back to `hl.dsp.focus` for Lua-configured Hyprland.
`window.rs` skips layer-shell covers (`layer::is_cover`), skips the synchronous
IPC call when the window was not yet visible (`!was_visible`), and schedules a
single 50 ms retry when needed, provided the window is still visible, unfocused,
not in the background, and not a cover. Like #3, the fallback needs Hyprland's
compositor socket. Tests in `hyprland_focus::tests` cover exact title matching,
no-fallback on unmatched non-empty titles, empty-title fallback, PID and mapping
filters, malformed replies and addresses, and the no-op without a Hyprland
instance.
Watch on upgrade: `window.rs` and `lib.rs` (`FORK PATCH: #7`).

### 8. Defer eager GPU renderer realization on silent launches

Before: `run_app` always called `prepare_renderer()` during activation, opening a
surfaceless `GskVulkanRenderer` (or GL renderer) and holding its GPU device memory even
when the app launched hidden in the tray (`-silent`) with zero windows open.
Now: `AppOptions::defer_renderer` (default `false`) lets a tray-only silent launch skip
`prepare_renderer()` until the first real window realizes its own renderer, while normal
windowed launches keep parallel eager GPU preparation unchanged.
Files: marked edits in `crates/nsh-platform-linux/src/app.rs`.
Tests: `app::tests::defer_renderer_skips_eager_renderer_preparation`.
Watch on upgrade: `app.rs` `AppOptions` and `connect_activate` (`FORK PATCH: #8`).

Drop a patch when an upstream release has it. Drop the fork when none is left.

## Using this fork

The product pins the exact commit with `[patch.crates-io]` entries in the root
`Cargo.toml`. Do not move the pin to a branch name: the pin is a commit hash.
