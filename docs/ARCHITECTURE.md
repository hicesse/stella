# Stella Architecture Blueprint

This document captures the pre-implementation architecture, security boundaries, and crate budget for **Stella**. For Cargo workflow and compilation rules, see [`docs/BUILD_RULES.md`](BUILD_RULES.md).

## 1. Core Design Principle: Decoupled Body & Brain

Stella separates the **always-running desktop companion** from the **optional AI assistant**:

```text
┌──────────────────────────────────────────────────────────┐
│  Stella Body (Always-on Rust binary, ~4–12 MB RAM)       │
│  • PlatformSurface (wlr-layer-shell / X11-XWayland)      │
│  • Physics & state machine (Idle, Fly, Perch, Drag)      │
│  • Safe PNG sprite loader + speech bubble renderer       │
│  • StatusNotifierItem tray + $XDG_RUNTIME_DIR/stella.sock│
└─────────────────────────▲────────────────────────────────┘
                          │ NDJSON over Unix Socket (0700)
┌─────────────────────────▼────────────────────────────────┐
│  Stella Brain (Phase 3 — Optional Python Sidecar)        │
│  • Natural-language intent & file search (mtime/content) │
│  • Strict directory allowlists + non-shell execvp        │
│  • Click-to-open user confirmation before opening paths  │
└──────────────────────────────────────────────────────────┘
```

### Why split them?
- **Zero idle AI overhead:** Phase 1–2 stays ultra-light with no LLM, HTTP, or TLS bloat in memory.
- **Rapid AI iteration later:** The Brain can evolve independently in Python without touching the rendering/windowing engine.
- **Security isolation:** The GUI Body never executes shell commands or scans arbitrary directories.

---

### 2. Display Compatibility Strategy (`PlatformSurface`)

Stella compiles to **one single binary** and selects its display driver at runtime:

1. Connect to `$WAYLAND_DISPLAY` and inspect advertised Wayland globals:
   - If `zwlr_layer_shell_v1` is available (Hyprland, Sway, River, KDE Plasma 6) → use **`WaylandLayerBackend`** (`wl_shm` + `wl_surface.set_input_region`).
   - Otherwise (GNOME Wayland without `wlr-layer-shell`, or pure X11 sessions) → use **`X11OverlayBackend`** (`override-redirect` + 32-bit ARGB TrueColor + `XFixes ShapeInput`).

#### Known GNOME Wayland Constraints (Verified)
- GNOME Shell does not expose `zwlr_layer_shell_v1`.
- Under XWayland fallback on GNOME Wayland:
  - 32-bit ARGB transparency, `XFixes` click-through input masks, and `override-redirect` `XMoveWindow` coordinate updates work cleanly.
  - Native Wayland windows are not visible in `_NET_CLIENT_LIST`, and global `XQueryPointer` coordinates are isolated when the cursor is over native Wayland surfaces.
  - Consequently, full-screen flight and screen-edge perching work out of the box, while cursor-following across native apps or perching on arbitrary GNOME windows is deferred to an optional GNOME Shell extension bridge in Phase 2+.

---

### 3. Lean Crate Budget

To keep compile times fast and disk/RAM footprint minimal, heavy frameworks (`tokio`, `wgpu`, `egui`, `tauri`, `gtk4-rs`) are excluded:

- **`x11rb`** (with `xfixes`, `shape`): Pure-Rust X11 wire protocol without `libX11` C pointer FFI.
- **`wayland-client` + `wayland-protocols-wlr`**: Native Wayland + `wlr-layer-shell`.
- **`png`** (+ optional **`tiny-skia`**): Bounds-checked sprite decoding and CPU 2D drawing.
- **`serde` + `serde_json`** *(or `miniserde`)*: Manifest, config, and IPC serialization.
- **`ksni`**: `StatusNotifierItem` system tray.

Event multiplexing uses a simple single-threaded `poll`/`epoll` loop over the display socket, `stella.sock`, and the frame timer.

---

### 4. Planned Repository Layout

```text
stella/
├── Cargo.toml
├── assets/
│   └── skins/
│       └── stella-default/
│           ├── skin.json
│           └── sheet.png
├── docs/
│   └── ARCHITECTURE.md
├── src/
│   ├── main.rs
│   ├── platform/
│   │   ├── mod.rs
│   │   ├── wayland_layer.rs
│   │   └── x11_overlay.rs
│   ├── companion/
│   │   ├── physics.rs
│   │   ├── state.rs
│   │   └── sprite.rs
│   ├── ui/
│   │   ├── bubble.rs
│   │   └── tray.rs
│   └── ipc/
│       └── socket.rs
└── brain/
```

---

### 5. Security & Safety Boundaries

1. **Asset & Skin Loading:** Enforce maximum image dimensions (e.g., `<= 1024x1024` per frame) and reject path traversal (`..` or absolute paths) inside `skin.json`.
2. **IPC Socket (`$XDG_RUNTIME_DIR/stella.sock`):** Create with `0700` user-only permissions and cap each NDJSON line at `64 KB`.
3. **Phase 3 AI Tool Execution:**
   - Never pass file paths through a shell (`sh -c` / `system()`). Always invoke `xdg-open` with an explicit argument array (`execvp`).
   - Restrict file search to explicitly allowlisted user directories and require a user click confirmation in Stella's speech bubble before opening any path.
   - Treat file contents read by the LLM as untrusted data (prompt-injection defense).
