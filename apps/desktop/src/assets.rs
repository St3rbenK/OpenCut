//! Files built into the app: the icons (Lucide, ISC) and the font (Inter, OFL).

use std::borrow::Cow;

use gpui::{App, AssetSource, Result, SharedString};

pub(crate) struct Assets;

/// Declares every icon once: its name in code and its file.
macro_rules! icons {
    ($($name:ident => $file:literal),* $(,)?) => {
        #[allow(dead_code)]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(crate) enum Icon { $($name),* }

        impl Icon {
            pub(crate) fn path(self) -> &'static str {
                match self { $(Self::$name => concat!("icons/", $file, ".svg")),* }
            }
        }

        fn icon_file(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icons! {
    AlignCenter => "align-center",
    AlignLeft => "align-left",
    AlignRight => "align-right",
    ArrowLeftRight => "arrow-left-right",
    ArrowRight => "arrow-right",
    AudioLines => "audio-lines",
    Blend => "blend",
    Bold => "bold",
    Bookmark => "bookmark",
    Captions => "captions",
    CaseUpper => "case-upper",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    Circle => "circle",
    ClipboardPaste => "clipboard-paste",
    Copy => "copy",
    Crop => "crop",
    Diamond => "diamond",
    Download => "download",
    Droplet => "droplet",
    EarOff => "ear-off",
    Ellipsis => "ellipsis",
    EllipsisVertical => "ellipsis-vertical",
    Eye => "eye",
    EyeOff => "eye-off",
    FilePlus2 => "file-plus-2",
    Film => "film",
    FlipHorizontal2 => "flip-horizontal-2",
    FlipVertical2 => "flip-vertical-2",
    Folder => "folder",
    FolderOpen => "folder-open",
    Frame => "frame",
    Gauge => "gauge",
    Hand => "hand",
    Heart => "heart",
    Image => "image",
    Info => "info",
    Italic => "italic",
    Keyboard => "keyboard",
    Languages => "languages",
    Layers => "layers",
    LayoutGrid => "layout-grid",
    Link => "link",
    List => "list",
    Lock => "lock",
    LockOpen => "lock-open",
    Magnet => "magnet",
    Maximize => "maximize",
    MessageCircle => "message-circle",
    Mic => "mic",
    Minimize => "minimize",
    Minus => "minus",
    Monitor => "monitor",
    Moon => "moon",
    MousePointer2 => "mouse-pointer-2",
    Move => "move",
    MoveHorizontal => "move-horizontal",
    Music => "music",
    PaintBucket => "paint-bucket",
    Palette => "palette",
    Pause => "pause",
    Pipette => "pipette",
    Play => "play",
    Plus => "plus",
    Ratio => "ratio",
    Redo2 => "redo-2",
    Repeat => "repeat",
    Replace => "replace",
    Rewind => "rewind",
    RotateCcw => "rotate-ccw",
    RotateCw => "rotate-cw",
    Save => "save",
    Scan => "scan",
    Scissors => "scissors",
    Search => "search",
    Settings => "settings",
    Shapes => "shapes",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    SlidersHorizontal => "sliders-horizontal",
    Snowflake => "snowflake",
    Sparkles => "sparkles",
    Split => "split",
    Square => "square",
    Star => "star",
    Sun => "sun",
    Timer => "timer",
    Trash2 => "trash-2",
    TriangleAlert => "triangle-alert",
    Type => "type",
    Undo2 => "undo-2",
    Unlink => "unlink",
    Upload => "upload",
    Volume2 => "volume-2",
    VolumeX => "volume-x",
    WandSparkles => "wand-sparkles",
    X => "x",
    ZoomIn => "zoom-in",
    ZoomOut => "zoom-out",
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(icon_file(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The interface's font, the same on every system.
pub(crate) const FONT: &str = "Inter";

pub(crate) fn load_fonts(cx: &App) {
    let fonts = [
        include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice(),
        include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice(),
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice(),
        include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice(),
    ];
    // Without them the system's own font is used.
    if let Err(error) = cx.text_system().add_fonts(fonts.map(Cow::Borrowed).to_vec()) {
        eprintln!("could not load the interface font: {error}");
    }
}
