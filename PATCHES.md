# Our patches on nsh

Base: upstream `v0.11.0` (`02c8f4fba`). The product
(`ShareX/ShareX-Canary`) builds branch `fork/v0.11.0` of `ShareX/nsh` at the pinned commit.
Check this list against the branch: `git log --no-merges v0.11.0..HEAD`.

| # | Where | What was wrong | Our issue | Commits | Upstream |
|---|---|---|---|---|---|
| 1 | `nsh-platform-linux` (Wayland) | A full-screen window above the dock was an ordinary `xdg_toplevel`: under panels and docks, no exclusive keyboard, one monitor of the compositor's choosing. | ShareX-Lite SXLIP003 (region capture overlay on Hyprland) | fc52c83c8, 9d019908a, 5caa3f9e0, 4ab1503ed | not proposed: Linux/Wayland-only and links a C library behind a cargo feature, which CONTRIBUTING.md excludes ("features only some platforms can support") |
| 2 | `nsh-core`, all platform crates | `desktop::Key` had no Print Screen, so a shortcut on it could not be parsed or given a portal trigger, and a global shortcut on Print never registered. | ShareX-Lite hotkeys | dropped on `v0.10.1` | Merged upstream as 03f4289ec (https://github.com/longbridge/nsh/pull/6280, 16 Dec 2026), included in `v0.10.1`. |
| 3 | `nsh-platform-linux` (Hyprland) | `xdg-desktop-portal-hyprland` takes `BindShortcuts` but binds no key: Hyprland fires a portal shortcut only for a key bound to its `global` dispatcher in the config. | ShareX-Lite hotkeys | c95b9742c, 23b4ba8be | not proposed: Hyprland-specific glue over its IPC socket |
| 4 | `nsh-core`, linux/macos/windows canvas | `Painter::draw_image` took only a URI, so a canvas could not composite an in-memory `ImageSrc::rgba`: its key reached the loader without the bytes. | ShareX-Lite region magnifier | b385e8be5, style dda19f09f | not proposed yet (see Details: why no PR was opened) |
| 5 | `Cargo.toml`, `nsh-gpu` | `wasm-bindgen = "=0.2.129"` conflicted with `russh-sftp 4.0.0` (`wasm-bindgen-futures ^0.4.80` -> `=0.2.130`) in `ShareX-Canary`. | ShareX-Canary#2009 | dropped on `v0.11.0` | Upstream relaxed `wasm-bindgen` to `"0.2.129"` in `v0.11.0`. |
| 6 | `nsh-platform-linux` (X11) | `WindowLevel::Floating` / `AboveDock` / `ScreenSaver` were ignored for normal GTK 4 windows (always-on-top was a no-op). | ShareX-Canary always-on-top | a3f4b9781 | not proposed yet: X11 runtime `dlopen` (`libX11.so.6`) EWMH `_NET_WM_STATE_ABOVE`; Wayland `xdg-shell` has no normal-window always-on-top protocol |
| 7 | `nsh-platform-linux` (Hyprland) | Tray menu clicks carry no XDG activation token, so GTK could show a window without focusing it or switching workspaces. | ShareX-Canary tray menu focus | 404567167, ba612172e | not proposed: Hyprland-specific IPC, like #3 |
| 8 | `nsh-platform-linux` | Menu stylesheet painted the theme background on every root, making transparent windows opaque. | ShareX-Canary transparent window | 5f339de02 | not proposed yet |
| 9 | `nsh-core`, all platform crates | `desktop::Key` had no Pause or Scroll Lock, so hotkeys on those keys could not be parsed or registered. | ShareX-Canary#2108 | 2dedb2e6c | not proposed yet |
| 10 | `nsh-core`, `nsh-platform-windows`, `nsh-platform-linux` | Global shortcut registration returned only `Answer<bool>`, hiding why registration failed. | ShareX-Canary#2108, #2106 | 9343226cf | not proposed yet |
| 11 | `nsh-core`, `nsh-platform-windows`, `nsh-platform-linux` | `TrayClickEvent` did not say which click it was, and only primary clicks were reported, so an app's middle and double click actions could not run. | ShareX-Canary#2103 | 2288b6640 | not proposed yet |
| 12 | `nsh-core`, `nsh-engine`, `nsh-testing`, `nsh-platform-linux`, `nsh-platform-windows`, `nsh-platform-macos` | An app could not tell whether the desktop has a tray, so on one without it a hidden app had no icon and no window. | ShareX-Canary tray status | 1ed50fb2b, 2e2b38083 | not proposed: a feature, proposing it needs Mike's yes |

| 16 | `nsh-platform-linux` | Tray menu entries were numbered by position, so a changed menu reused numbers: Plasma showed entries twice and one as a heading, and a late click could run another entry. Numbers 13-15 are taken on the `v0.12.0` line. | ShareX-Canary tray menu on Plasma | 66fa4e3fe | not proposed yet |

Version suffix: `0.11.0+sharex.5`.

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

## 8. Transparent windows stay transparent (Linux)

The menus' style sheet paints the theme background on every root
(`.nsh-dark`, `.nsh-light`). It is added after the system sheet at the same GTK
priority, so it overrode the system sheet's `window.nsh-transparent` rule: a
transparent window, such as a screen-recording frame over the desktop, was
painted solid. `menu_style::css` now clears the root's background again inside
`window.nsh-transparent`.
Watch on upgrade: `menu_style.rs`.

### 9. `Key::Pause` and `Key::ScrollLock`

Cause: `crates/nsh-core/src/desktop.rs` `Key` lacked `Pause` and `ScrollLock`
variants (unlike `PrintScreen` from patch #2), so shortcuts on those keys could
not be parsed or mapped by platform backends.
Now: adds `Key::Pause` (`pause`/`pausebreak`, label `Pause`) and
`Key::ScrollLock` (`scrolllock`/`scroll`, label `ScrollLock`), returning `None`
from `Shortcut::keystroke()`. Wires Windows (`VK_PAUSE` `0x13`, `VK_SCROLL`
`0x91`, and `VK_CANCEL` `0x03` when `ctrl` is held with `Key::Pause`), Linux
(`Pause`, `Scroll_Lock`), macOS (`NSPauseFunctionKey` `0xF730` / F15 key code
113, `NSScrollLockFunctionKey` `0xF72F` / F14 key code 107), and GPUI chrome.
Tests: `desktop::tests::shortcuts_parse`, Linux
`global_shortcut::tests::pause_and_scroll_lock_have_triggers_the_portal_binds`,
Windows `global_shortcut::tests::pause_and_scroll_lock_map_to_virtual_keys`.
Windows and macOS edits are not compiled on Linux.
Watch on upgrade: `Key` matches in `desktop.rs` and platform `chrome.rs` /
`global_shortcut.rs` (`FORK PATCH: #9`).

### 10. Global shortcut registration error reason

Cause: `register_global_shortcut` only returned `Answer<bool>`, so callers could
not distinguish invalid keystrokes, unsupported platforms, embedded windows, or
hotkeys already taken by another application.
Now: keeps `register_global_shortcut` unchanged and adds
`register_global_shortcut_result(keystroke, on_press) -> Answer<Result<(), String>>`
using `GlobalRegistration` in `element/menus.rs`. `core/components.rs` reads an
optional `"error": PayloadValue::Str` field from the `EventKind::Menu` response,
falling back to a generic failure string when `registered: false` omits it.
Windows (`global_shortcut.rs`, `chrome.rs`) and Linux (`global_shortcut.rs`)
report concrete error messages (including `ERROR_HOTKEY_ALREADY_REGISTERED` /
`0x80070581` on Windows).
Tests: `element::desktop::tests::register_global_shortcut_result_reports_parse_and_platform_errors`,
`core::tests::rust_menus::rust_global_shortcut_result_reports_platform_outcome`,
Windows `global_shortcut::tests::already_registered_error_has_clear_message`.
Windows edits are not compiled on Linux.
Watch on upgrade: `element/desktop.rs`, `element/menus.rs`,
`core/components.rs`, platform `global_shortcut.rs` (`FORK PATCH: #10`).

### 11. Tray middle and double clicks

Before: only primary tray clicks reached `Tray::on_click`, with no way to tell
which click it was.
Now: `TrayClickEvent` has `kind` (`TrayClickKind::Primary`, `Middle`, `Double`)
(plus `Keyboard` for Enter or Space on Windows, which goes to `on_click`)
and `Tray::on_other_click` receives the middle and double clicks, so `on_click`
behaves as before. The platform sends `"kind"` in the `EventKind::Menu` payload.
Windows reports both (`WM_MBUTTONUP`, `WM_LBUTTONDBLCLK`; a double click still
reports a primary click before and after, which the app separates). Linux reports
a middle click where the panel calls `SecondaryActivate`; macOS reports neither.
Rust only: the TS `Tray` has no `onOtherClick`.
Tests: `core::tests::rust_menus` (the tray click test).
Watch on upgrade: `element/desktop.rs`, `element/menus.rs`,
`core/components.rs`, platform `tray.rs` (`FORK PATCH: #11`).

### 12. Tray status

Before: `set_tray` shows nothing where no panel hosts tray icons (stock GNOME), and
the app was told nothing. The Linux watch for `org.kde.StatusNotifierWatcher`
existed only while a tray was set, and ignored the watcher going away.
Now: `element::desktop::tray_status()` (Rust only) reads `TrayStatus::Unknown`,
`Available` or `Unavailable`. Windows and macOS report `Available`. Linux watches
the watcher from engine start: it counts as soon as it appears, and as missing
after 10 s from start, or 5 s after it goes away (a panel restarting), also where
there is no session bus. `nsh_testing::Headless::set_tray_status` sets it in tests.
Known limit: a watcher whose panel draws no icons still counts as `Available`.
The GPUI, mobile and web hosts stay `Unknown`.
Tests: `tray::tests::a_missing_watcher_counts_only_once_it_has_lasted`,
`tray::tests::no_session_bus_counts_as_no_tray`,
`nsh-testing/tests/tray_status.rs`. Windows and macOS edits are not compiled on Linux.
Watch on upgrade: `element/ambient.rs`, `element/desktop.rs`, `nsh-engine` messages,
platform `surface.rs`, Linux `tray.rs` (`FORK PATCH: #12`).

### 16. Tray menu numbers

Cause: `tray.rs` numbered entry `n` as `entries[n - 1]`. Plasma's importer keeps one
action per number across the whole menu and sets "separator" only when it creates it,
so a reused number showed a second copy or turned a label into a heading.
Now: a changed menu (`same_layout` false) gets numbers never used before; one with
only new actions keeps them. The root stays 0. Layout, property and click lookups
go by number, so an old one finds nothing.
Tests: `tray::tests::a_changed_menu_never_repeats_a_number`,
`the_same_layout_keeps_its_numbers`, `an_old_number_finds_nothing`.
Watch on upgrade: `tray.rs` numbering (`identify`, `find`, `layout`).

Drop a patch when an upstream release has it. Drop the fork when none is left.

## Using this fork

The product pins the exact commit with `[patch.crates-io]` entries in the root
`Cargo.toml`. Do not move the pin to a branch name: the pin is a commit hash.
