# Our patches on nsh

Base: upstream `v0.9.0` (`24aaed6cad66d4456cbaae5145694dd9c1aafae0`). The product
(fiscava/ShareX-Lite) builds branch `kovaforge/sharex-lite` at the pinned commit below.
Check this list against the branch: `git log --no-merges v0.9.0..kovaforge/sharex-lite`.

| # | Where | What was wrong | Our issue | Commits | Upstream |
|---|---|---|---|---|---|
| 1 | `nsh-platform-linux` (Wayland) | The GTK 4 backend has no `zwlr_layer_shell_v1` support, so a fullscreen region-capture overlay can sit under panels and docks and cannot span monitors with an exclusive grab. | ShareX-Lite SXLIP003 (region capture overlay on Hyprland) | none yet (planned) | not proposed yet: the fix is large enough that upstream may prefer a general overlay API |

## Details

### 1. Wayland layer-shell overlay support (planned)

What it does now: `nsh-platform-linux` mounts every window as an ordinary GTK 4
application window. A region-capture overlay needs a layer-shell surface
(`zwlr_layer_shell_v1`) so it covers panels and docks across every monitor and can
take an exclusive keyboard grab while the user drags a region.

Planned approach, smallest first:

1. A thin native bridge behind `sharex-region` that asks `gtk4-layer-shell` (already
   available on the target desktop) for a layer surface, rather than teaching
   `nsh-platform-linux` about layer shells.
2. Only if that is not enough: a small `nsh-platform-linux` patch exposing an
   overlay window kind on Wayland.

Files that would be touched: `crates/nsh-platform-linux/src/` (window creation) and
`crates/nsh-core/src/desktop/window.rs` (the overlay window kind). Every edit in an
upstream file carries a `FORK PATCH: #<issue>` comment.

Not checked yet: Hyprland behaviour with panels and docks, multi-monitor spanning,
and exclusive keyboard grab.

## Using this fork

The product pins the exact commit with `[patch.crates-io]` entries in the root
`Cargo.toml`. Do not move the pin to a branch name: the pin is a commit hash.
