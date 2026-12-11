# Stella Build Rules

Keep builds fast, binaries lightweight, and disk usage lean by following these rules on every update.

## 1. Day-to-Day Cargo Workflow

- **Fast check while editing (no link):**
  ```bash
  cargo check
  ```
- **Run and test locally (incremental debug build):**
  ```bash
  cargo run
  ```
- **Measure true RAM / FPS or build a binary to ship:**
  ```bash
  cargo build --release
  ```
- **Assets, skins, configs, and Phase 3 Python Brain changes:**
  No Cargo build is required — just restart or reload Stella.

## 2. Do Not Run `cargo clean` Routinely

- Incremental compilation caches compiled dependencies (`x11rb`, `wayland-client`, `png`, etc.) in `target/`.
- Running `cargo build --release` **without** `cargo clean` produces the **same optimized runtime binary** as building from scratch, because Cargo tracks hashes of all sources, flags, and dependency versions.
- **Only run `cargo clean`** when reclaiming disk space after upgrading the Rust toolchain or significantly changing dependencies.
- If you only want to rebuild Stella's own crate without wiping compiled dependencies, run:
  ```bash
  cargo clean -p stella
  ```

## 3. Cargo Profile Rule

Keep dev builds responsive without slowing down incremental edits by compiling dependencies with optimizations once (cached) while leaving `stella` itself fast to recompile:

```toml
[profile.dev]
opt-level = 0

[profile.dev.package."*"]
opt-level = 2

[profile.release]
opt-level = "z"
lto = "thin"
codegen-units = 1
strip = true
```

## 4. Lean Crate Budget

To keep compile times short, disk usage low, and idle RAM around ~4–12 MB:

- **Allowed core crates:** pure-protocol display (`x11rb`, `wayland-client`, `wayland-protocols-wlr`), safe image/2D (`png`, optional `tiny-skia`), minimal serialization (`serde` + `serde_json` or `miniserde`), and tray (`ksni`).
- **Disallowed in the always-on Body:** `tokio`, `wgpu`, `egui`, `tauri`, `gtk4-rs`, Electron/WebView, or embedded LLM/HTTP stacks (all AI features belong in the optional Phase 3 Brain sidecar over `$XDG_RUNTIME_DIR/stella.sock`).

## 5. Toolchain Storage Hygiene (Optional)

If your root (`/`) partition is small, keep Rust's toolchain and crate cache on a secondary volume by exporting before installing/building:

```bash
export RUSTUP_HOME="/path/to/storage/.rustup"
export CARGO_HOME="/path/to/storage/.cargo"
export PATH="$CARGO_HOME/bin:$PATH"
```
