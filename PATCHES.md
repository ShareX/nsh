# Our patches on nsh

Base: upstream `v0.9.0` (`24aaed6cad66d4456cbaae5145694dd9c1aafae0`). The product
(fiscava/ShareX-Lite) builds branch `sharex-lite` of ShareX/nsh (also pushed to KovaForge/nsh as `kovaforge/sharex-lite`) at the pinned commit below.
Check this list against the branch: `git log --no-merges v0.9.0..kovaforge/sharex-lite`.

| # | Where | What was wrong | Our issue | Commits | Upstream |
|---|---|---|---|---|---|
| 1 | `nsh-platform-linux` (Wayland) | A full-screen window above the dock was an ordinary `xdg_toplevel`: under panels and docks, no exclusive keyboard, one monitor of the compositor's choosing. | ShareX-Lite SXLIP003 (region capture overlay on Hyprland) | 6e062374f, then fixes 890fab619 (broken build, superseded), 5f904ade8, 7caeaaeab | not proposed: Linux/Wayland-only and links a C library behind a cargo feature, which CONTRIBUTING.md excludes ("features only some platforms can support") |
| 2 | `nsh-core`, all platform crates | `desktop::Key` had no Print Screen, so a shortcut on it could not be parsed or given a portal trigger, and a global shortcut on Print never registered. | ShareX-Lite hotkeys | d1b9e6754 | https://github.com/longbridge/nsh/pull/6280 (branch `upstream-pr/shortcut-print-screen` on ShareX/nsh) |
| 3 | `nsh-platform-linux` (Hyprland) | `xdg-desktop-portal-hyprland` takes `BindShortcuts` but binds no key: Hyprland fires a portal shortcut only for a key bound to its `global` dispatcher in the config. | ShareX-Lite hotkeys | 8e4ffc331 | not proposed: Hyprland-specific glue over its IPC socket |

Version suffix: 3d75f1d63 (`0.9.0+kovaforge.1`).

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

Drop a patch when an upstream release has it. Drop the fork when none is left.

## Using this fork

The product pins the exact commit with `[patch.crates-io]` entries in the root
`Cargo.toml`. Do not move the pin to a branch name: the pin is a commit hash.
