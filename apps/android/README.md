# OpenCut for Android

A CapCut-style editor for phones on the same Rust engine as the desktop app
(`crates/editor`, reached over JNI from `apps/android/rust`). The UI is
Kotlin + Jetpack Compose.

**Preview**, for Android 10 and up. What it does today:

- New project → pick a video; **+** at the end of the main track adds more, or music.
- The playhead stays in the middle: drag the tracks to scrub, pinch to zoom, tap to select,
  drag the edges of the selected clip to trim.
- Split, speed (pitch kept), volume, sound fades, Fit/Fill, auto-duck, delete; transitions on cuts.
- Text and captions (style, color), **auto captions** on the phone (whisper.cpp), overlays, audio tracks.
- Format (16:9, 9:16, …), undo/redo, projects saved in the app, **export to the gallery** (H.264 via MediaCodec).

## Building

Needs the Android SDK and NDK, Java 17+, Rust with the `aarch64-linux-android` and
`x86_64-linux-android` targets, [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk), and bun.

```sh
apps/android/build-android.sh debug                 # both ABIs
ABIS=x86_64 apps/android/build-android.sh debug     # emulator only
adb install apps/android/app/build/outputs/apk/debug/app-debug.apk
```

The first build compiles FFmpeg for each ABI (`crates/media/setup/setup.ts --target android-…`).
Releases ship a debug-signed APK until there is a release key. That key changes with every release
build, so uninstall the app (which deletes its projects) before installing another release.
