# OpenCut Desktop

Built with [GPUI](https://www.gpui.rs).

> [!WARNING]
> Very early.

## Editing

- **Media → Import media** adds videos or audio to the library and the end of the video track (files passed on the command line open too).
- **Space** plays with sound; click or drag on the timeline to scrub; ←/→ move one second.
- **S** (or Cmd/Ctrl-B) splits the clip under the playhead; **Backspace** deletes the selected clip and later clips close the gap.
- **Export video** renders the timeline to an MP4 with the captions burned in: H.264 from the system encoder (VideoToolbox on macOS, Media Foundation on Windows), falling back to MPEG-4 where there is none, and AAC sound. Size and frame rate follow the first clip, up to 1080p.

## Captions

The caption list, timeline and preview share one selection:

- Click selects one caption, Shift-click selects a range, Cmd/Ctrl-click adds or removes one.
- Cmd/Ctrl-A selects all, Esc clears, Backspace/Delete removes the selected captions.
- The inspector edits font size, color, bold, italic, background and position for every selected caption at once (fields that differ show as mixed).
- Import/export `.srt` from the caption list.

## Running

Rust is pinned in `.prototools` at the repo root (`proto use` installs it).

Decoding uses FFmpeg's shared libraries. Get the pinned build once (a prebuilt on Windows and Linux, built from source on macOS) and point `FFMPEG_DIR` at it:

```sh
bun run crates/media/setup/setup.ts
export FFMPEG_DIR=$PWD/.cache/media/ffmpeg-8.1.3-macos-aarch64   # your platform
```

On Windows, also put `%FFMPEG_DIR%\bin` on `PATH` and, for bindgen, set `LIBCLANG_PATH` to LLVM's `bin`.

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

Pushing a `desktop-v*` tag runs `.github/workflows/desktop-release.yml`, which builds a universal macOS `.app` (`.dmg`/`.zip`) and a Windows `.exe` (`.zip`), each with the FFmpeg libraries it needs, and publishes them as a GitHub release. The builds are not code-signed yet.
