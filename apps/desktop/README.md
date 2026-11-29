# OpenCut Desktop

Built with [GPUI](https://www.gpui.rs).

> [!WARNING]
> Very early.

## Captions

The caption list, timeline and preview share one selection:

- Click selects one caption, Shift-click selects a range, Cmd/Ctrl-click adds or removes one.
- Cmd/Ctrl-A selects all, Esc clears, Backspace/Delete removes the selected captions.
- The inspector edits font size, color, bold, italic, background and position for every selected caption at once (fields that differ show as mixed).
- Import/export `.srt` from the caption list.

## Running

Rust is pinned in `.prototools` at the repo root (`proto use` installs it).

```sh
moon run desktop:dev     # cargo run
moon run desktop:check   # cargo check
moon run desktop:build   # cargo build --release
```

Macs with only the Command Line Tools (no Xcode `metal` compiler) can build with `cargo run --features runtime-shaders`.

The first build compiles GPUI from source and takes a while. The root `Cargo.lock` is committed.

## Platform requirements

- **macOS**: Xcode command line tools (Metal renderer).
- **Windows**: no extra dependencies (Win32 + DirectWrite).
- **Linux**: renders via Vulkan (Blade), windows via Wayland or X11 (both enabled by default). System packages (Debian/Ubuntu names): `libvulkan1` + working Vulkan drivers, `libwayland-dev`, `libx11-xcb-dev`, `libxkbcommon-x11-dev`, `libfontconfig-dev`, plus a C toolchain and `cmake`.
- **WSL2/WSLg**: uses XWayland automatically when available. GPUI 0.2.2 requires `xdg_wm_base` v2–5, while WSLg advertises v1.

## Releases

Pushing a `desktop-v*` tag runs `.github/workflows/desktop-release.yml`, which builds a universal macOS `.app` (`.dmg`/`.zip`) and a Windows `.exe` (`.zip`) and publishes them as a GitHub release. The builds are not code-signed yet.
