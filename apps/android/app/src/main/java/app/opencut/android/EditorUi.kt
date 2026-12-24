package app.opencut.android

import androidx.compose.foundation.ScrollState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import app.opencut.android.timeline.TimelineState

/** What has to be selected for a panel to make sense. When it no longer is, the panel closes. */
enum class Need { Nothing, Clip, Item }

/** Everything that can take the place of the bottom toolbar. EditorScreen's `PanelHost` shows each. */
sealed class Panel(val need: Need = Need.Nothing) {
    // panels/MediaPanel.kt
    data object Import : Panel()
    data object Library : Panel()
    data object Replace : Panel(Need.Clip)

    // panels/TextPanels.kt. TextEdit adds a text while none is selected.
    data object TextEdit : Panel()
    data object TextStyle : Panel(Need.Item)
    data object TextAnimation : Panel(Need.Item)
    data object TextTemplates : Panel()
    data object Shapes : Panel()
    data object CaptionsList : Panel()
    data object AutoCaptions : Panel()

    // panels/LookPanels.kt
    data object Filters : Panel(Need.Clip)
    data object Adjust : Panel(Need.Clip)
    data object Effects : Panel(Need.Clip)
    data object Transform : Panel(Need.Clip)
    data object Mask : Panel(Need.Clip)
    data object ChromaKey : Panel(Need.Clip)
    data object Blend : Panel(Need.Clip)
    data object Background : Panel(Need.Clip)
    data object Animations : Panel(Need.Clip)
    data object Keyframes : Panel(Need.Clip)
    data object Speed : Panel(Need.Clip)
    data object Transitions : Panel()

    // panels/SoundPanels.kt
    data object Volume : Panel(Need.Clip)
    data object SoundTools : Panel(Need.Clip)
    data object Beats : Panel(Need.Clip)
    data object VoiceOver : Panel()
    data object Music : Panel()

    // panels/ExportPanel.kt
    data object Export : Panel()
    data object Format : Panel()
}

/** The tools behind a category of the main toolbar. */
enum class ToolGroup { Audio, Text, Captions }

/** Where picked media goes. [key] is what `Editor.import` calls it. */
enum class ImportTarget(val key: String) { Main("main"), Overlay("overlay"), Audio("audio") }

/** What the editor screen is showing. Panels reach it through [LocalEditorUi]. */
class EditorUi {
    var panel by mutableStateOf<Panel?>(null)
        private set
    var group by mutableStateOf<ToolGroup?>(null)
    var fullScreen by mutableStateOf(false)

    /** Zoom, scroll and the like. Here, so that they outlast a panel hiding the timeline. */
    val timeline = TimelineState()

    private var tools: Any? = null
    private var toolScroll = ScrollState(0)

    /** Where the toolbar is scrolled to: at the first tool for a new [set] of them, where it was after a panel. */
    fun toolScroll(set: Any): ScrollState {
        if (tools != set) {
            tools = set
            toolScroll = ScrollState(0)
        }
        return toolScroll
    }

    /** Where Panel.Import puts what is picked. */
    var importTarget by mutableStateOf(ImportTarget.Main)
        private set

    /** For Panel.Transitions: the clip before the cut. */
    var cut by mutableStateOf<Long?>(null)
        private set

    /** Kept while the panel is closed; the top bar sums them up. */
    var export by mutableStateOf(ExportOptions())

    fun open(panel: Panel) {
        this.panel = panel
    }

    fun openImport(target: ImportTarget) {
        importTarget = target
        open(Panel.Import)
    }

    fun openTransitions(clipBefore: Long) {
        cut = clipBefore
        open(Panel.Transitions)
    }

    fun closePanel() {
        panel = null
    }
}

val LocalEditorUi = staticCompositionLocalOf<EditorUi> { error("only inside EditorScreen") }
