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
    ALargeSmall => "a-large-small",
    Activity => "activity",
    AlignCenter => "align-center",
    AlignJustify => "align-justify",
    AlignLeft => "align-left",
    AlignRight => "align-right",
    Aperture => "aperture",
    ArrowDown => "arrow-down",
    ArrowDownAZ => "arrow-down-a-z",
    ArrowDownToLine => "arrow-down-to-line",
    ArrowLeft => "arrow-left",
    ArrowLeftRight => "arrow-left-right",
    ArrowLeftToLine => "arrow-left-to-line",
    ArrowRight => "arrow-right",
    ArrowRightToLine => "arrow-right-to-line",
    ArrowUp => "arrow-up",
    ArrowUpDown => "arrow-up-down",
    ArrowUpToLine => "arrow-up-to-line",
    AudioLines => "audio-lines",
    AudioWaveform => "audio-waveform",
    Blend => "blend",
    Bold => "bold",
    Bookmark => "bookmark",
    Bot => "bot",
    Brush => "brush",
    Captions => "captions",
    CaseUpper => "case-upper",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ChevronsDownUp => "chevrons-down-up",
    ChevronsLeftRight => "chevrons-left-right",
    ChevronsUpDown => "chevrons-up-down",
    Circle => "circle",
    CircleAlert => "circle-alert",
    CircleCheck => "circle-check",
    CircleDot => "circle-dot",
    CircleHelp => "circle-help",
    Clapperboard => "clapperboard",
    ClipboardPaste => "clipboard-paste",
    Clock => "clock",
    Cloud => "cloud",
    Component => "component",
    Contrast => "contrast",
    Copy => "copy",
    Crop => "crop",
    Diamond => "diamond",
    DiamondFill => "diamond-fill",
    DiamondMinus => "diamond-minus",
    DiamondPlus => "diamond-plus",
    Disc3 => "disc-3",
    Download => "download",
    Droplet => "droplet",
    Drum => "drum",
    EarOff => "ear-off",
    Ellipsis => "ellipsis",
    EllipsisVertical => "ellipsis-vertical",
    Eraser => "eraser",
    Expand => "expand",
    Eye => "eye",
    EyeOff => "eye-off",
    FastForward => "fast-forward",
    FileAudio => "file-audio",
    FilePlus2 => "file-plus-2",
    FileVideo => "file-video",
    Film => "film",
    Flag => "flag",
    FlipHorizontal2 => "flip-horizontal-2",
    FlipVertical2 => "flip-vertical-2",
    Focus => "focus",
    FoldHorizontal => "fold-horizontal",
    Folder => "folder",
    FolderOpen => "folder-open",
    Frame => "frame",
    Gauge => "gauge",
    Grid2x2 => "grid-2x2",
    Grid3x3 => "grid-3x3",
    Group => "group",
    Hand => "hand",
    Heading => "heading",
    HeadphoneOff => "headphone-off",
    Headphones => "headphones",
    Heart => "heart",
    History => "history",
    Image => "image",
    ImagePlus => "image-plus",
    Info => "info",
    Italic => "italic",
    Keyboard => "keyboard",
    Languages => "languages",
    Layers => "layers",
    LayoutGrid => "layout-grid",
    Link => "link",
    Link2 => "link-2",
    List => "list",
    ListFilter => "list-filter",
    LoaderCircle => "loader-circle",
    LocateFixed => "locate-fixed",
    Lock => "lock",
    LockOpen => "lock-open",
    Magnet => "magnet",
    Maximize => "maximize",
    Megaphone => "megaphone",
    MessageCircle => "message-circle",
    MessageSquare => "message-square",
    Mic => "mic",
    MicOff => "mic-off",
    Minimize => "minimize",
    Minus => "minus",
    Monitor => "monitor",
    Moon => "moon",
    MousePointer2 => "mouse-pointer-2",
    Move => "move",
    MoveHorizontal => "move-horizontal",
    MoveVertical => "move-vertical",
    Music => "music",
    PaintBucket => "paint-bucket",
    Palette => "palette",
    PanelBottom => "panel-bottom",
    PanelLeft => "panel-left",
    PanelRight => "panel-right",
    Pause => "pause",
    Pencil => "pencil",
    Phone => "phone",
    Pipette => "pipette",
    Play => "play",
    Plus => "plus",
    Proportions => "proportions",
    Ratio => "ratio",
    RectangleHorizontal => "rectangle-horizontal",
    RectangleVertical => "rectangle-vertical",
    Redo2 => "redo-2",
    Repeat => "repeat",
    Replace => "replace",
    Rewind => "rewind",
    RotateCcw => "rotate-ccw",
    RotateCw => "rotate-cw",
    Save => "save",
    Scaling => "scaling",
    Scan => "scan",
    Scissors => "scissors",
    ScissorsLineDashed => "scissors-line-dashed",
    Search => "search",
    Settings => "settings",
    Shapes => "shapes",
    Shrink => "shrink",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    SlidersHorizontal => "sliders-horizontal",
    SlidersVertical => "sliders-vertical",
    Smile => "smile",
    Snowflake => "snowflake",
    Sparkles => "sparkles",
    Spline => "spline",
    Split => "split",
    Square => "square",
    SquareDashed => "square-dashed",
    SquareSplitHorizontal => "square-split-horizontal",
    SquareStack => "square-stack",
    Star => "star",
    StepBack => "step-back",
    StepForward => "step-forward",
    Sticker => "sticker",
    Sun => "sun",
    SwatchBook => "swatch-book",
    Thermometer => "thermometer",
    Timer => "timer",
    Trash2 => "trash-2",
    Triangle => "triangle",
    TriangleAlert => "triangle-alert",
    Tv => "tv",
    Type => "type",
    Undo2 => "undo-2",
    UnfoldHorizontal => "unfold-horizontal",
    Ungroup => "ungroup",
    Unlink => "unlink",
    Upload => "upload",
    Vibrate => "vibrate",
    Volume2 => "volume-2",
    VolumeX => "volume-x",
    WandSparkles => "wand-sparkles",
    X => "x",
    Zap => "zap",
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
