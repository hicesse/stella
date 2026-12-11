# Stella

A lightweight, cross-distro Linux desktop companion built for modern **Wayland** and **X11** desktops, designed with a clean **Body + Brain** split so a small always-on mascot can later connect to an optional AI file-assistant sidecar.

> **Status:** Phase 0 Complete — Minimal Rust display spike verified (`wlr-layer-shell` + `X11/XWayland` auto-detection).
> Detailed design notes live in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) and Cargo workflow rules live in [`docs/BUILD_RULES.md`](docs/BUILD_RULES.md).

## Goals

- **Single binary across Linux distros:** Works on Ubuntu, Arch, Fedora, and X11/Wayland desktops by auto-detecting the active display backend at startup.
- **Lightweight always-on Body:** Targets ~4–12 MB RAM and <1% idle CPU using minimal pure-protocol Rust crates (no Electron, WebView, or heavy async/GPU frameworks).
- **Interactive desktop presence:** Flies around the workspace, rests/perches on screen edges, reacts to dragging/clicks, and supports customizable PNG sprite packs.
- **Future AI Brain (Phase 3):** Optional decoupled sidecar over a local Unix domain socket for natural-language file lookup (e.g., files edited yesterday), safe previewing, and user-confirmed `xdg-open` launching.

## Planned Tech Stack

| Layer | Planned Technology | Purpose |
| :--- | :--- | :--- |
| **Desktop Body** | Minimal Rust (`x11rb`, `wayland-client`, `wayland-protocols-wlr`) | Pure-protocol X11/XWayland + `wlr-layer-shell` rendering and event loop |
| **2D Sprites & UI** | `png` + `tiny-skia` *(optional)* | Bounds-checked sprite sheets and speech-bubble rendering |
| **Tray Integration** | `ksni` *(StatusNotifierItem D-Bus)* | Cross-desktop tray menu (Summon, Sleep, Click-through, Quit) |
| **Local IPC** | Unix Domain Socket (`$XDG_RUNTIME_DIR/stella.sock`) | Bounded NDJSON protocol (`0700` permissions) linking Body and Brain |
| **AI Brain *(Phase 3)*** | Python sidecar *(optional, on-demand)* | Natural-language file search and tool execution with explicit confirmation |

## Planned Display Backend Strategy

Linux compositors differ in how they permit floating, transparent, click-through windows:

1. **Wayland (`wlr-layer-shell`):** Used automatically on compositors exposing `zwlr_layer_shell_v1` (e.g., Hyprland, Sway, River, KDE Plasma 6) for native overlay surfaces and `wl_region` click-through hitboxes.
2. **X11 / XWayland (`override-redirect` + 32-bit ARGB + `XFixes ShapeInput`):** Used on Xorg sessions (XFCE, i3, Mint) and as the automatic fallback on Wayland compositors without `wlr-layer-shell` (such as GNOME Shell).

## Roadmap

- **Phase 0 — Toolchain & Display Spike:** Verify minimal Rust `x11rb` + `wayland-client` compilation and transparent click-through movement across target sessions.
- **Phase 1 — Core Companion:** Implement `PlatformSurface`, sprite-pack loader (`skin.json` + PNG), flight/perch/drag physics, tray icon, and multi-monitor clamping.
- **Phase 2 — Compositor Awareness & Packaging:** Optional per-compositor window-perching adapters (`hyprctl`, Sway IPC, X11 EWMH) and distro packaging (`.deb`, Arch `PKGBUILD`, AppImage).
- **Phase 3 — Speech Bubbles & AI Brain:** Add bubble UI + prompt input wired over `stella.sock` to an optional Python AI sidecar with allowlisted folders and non-shell `xdg-open` execution.

## Development Prerequisites *(Target)*

- **Rust toolchain** (`rustup` / `cargo`) — can be placed in a custom location via `RUSTUP_HOME` and `CARGO_HOME` to keep `/` root storage clean.
- **Linux session:** Wayland (`wlr-layer-shell` or XWayland) or X11.
- **Python 3** *(Phase 3 only)* for the optional AI Brain sidecar.
