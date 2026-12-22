OpenCut desktop app, built with GPUI (100% Rust), decoding with FFmpeg.

**New in this version**
- **OpenCut for Linux** (x86_64).
- **Photos** as clips (PNG, JPEG, WebP, BMP), any length, on the main track or as overlays with transparency.
- **Zoom, rotation, opacity, mirror and flip** for every clip; drag the picture in the preview to move it.
- **Color**: nine filters, plus brightness, contrast, saturation, temperature, fade and vignette.
  One click gives every clip the same colors.
- **Remove a green or blue background** (chroma key).
- **Freeze frame** (F), **duplicate** (Ctrl/Cmd+D), **copy, cut and paste** clips, captions and text.
- **Detach audio** (Ctrl/Cmd+Shift+D): a video's sound moves to its own audio track, in the same place.
- **Seven more transitions**: flash white, wipe and slides in every direction, zoom, circle.
- Portrait videos recorded on a phone now show upright.
- Drop files on the window to import them; press **?** for the keyboard shortcuts.
- The preview is bigger and fits the window.

Projects saved by this version don't open in older ones; older projects open here.

**Everything it does** (the timeline works like CapCut's)
- **Projects**: save and open `.opencut` projects, recent projects, autosave with recovery, and relinking
  media that moved. OpenCut tells you when a new version is out.
- **Format**: 16:9, 9:16 (TikTok/Reels/Shorts), 1:1, 4:5, 4:3 or original; clips fit or fill the frame.
- **Tracks**: overlay videos and photos, and audio tracks for music and narration, with volume per clip
  and mute per track. Snap and waveforms on the timeline.
- **Speed** 0.25×–4× per clip (the voice keeps its pitch), **fade in/out**, and **auto-duck** to lower
  music under a voice.
- **Text and captions**: style several at once; import and export `.srt`.
- **Auto captions** in 30 languages, from all tracks, one track or one clip. Runs on your computer;
  download a speech model (82, 264 or 539 MB) once.
- **Undo / redo** for everything.
- **Export**: MP4 up to 4K, choosing frame rate and quality, with the expected file size.

**Downloads**
- **Windows 10/11** (x64): run `OpenCut-…-setup.exe` (no administrator rights needed); or the portable
  `.zip`: unzip the whole folder and run `OpenCut.exe`
- **macOS 11+** (Apple silicon + Intel): open the `.dmg` and drag OpenCut onto Applications
- **Linux** (x86_64, glibc 2.35 or newer, Vulkan): unpack the `.tar.gz` and run `./install.sh`, or start
  `./opencut-desktop` straight from the folder
- **Android 10+** (early preview; exporting is still being checked on some phones):
  `OpenCut-…-android.apk`. Before installing a later version you will have to uninstall this one, which
  deletes the projects in the app: the signing key still changes between versions.

These builds are not code-signed yet.
- macOS: right-click OpenCut.app → Open the first time, or run `xattr -cr /Applications/OpenCut.app`.
- Windows: in the SmartScreen prompt choose "More info" → "Run anyway".

FFmpeg is included under the LGPL 2.1 (licence and build recipe in the app's FFmpeg folder). On Linux,
the first export downloads the OpenH264 Video Codec provided by Cisco Systems, Inc.
