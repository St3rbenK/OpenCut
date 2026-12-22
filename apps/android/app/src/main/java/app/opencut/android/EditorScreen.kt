package app.opencut.android

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.filled.AspectRatio
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.ClosedCaption
import androidx.compose.material.icons.filled.ContentCut
import androidx.compose.material.icons.filled.Crop
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.FormatBold
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.TextDecrease
import androidx.compose.material.icons.filled.TextIncrease
import androidx.compose.material.icons.filled.Title
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.io.File
import kotlin.math.ln
import kotlin.math.pow

/** Which bottom sheet is open. */
private enum class Sheet { None, Speed, Volume, Fades, Text, Captions, Format, Transition, Export, AddMedia }

@Composable
fun EditorScreen(project: File?, onClose: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val editor = remember { Editor(context, scope).also { if (project != null) it.open(project) } }
    DisposableEffect(Unit) { onDispose { editor.close() } }
    var sheet by remember { mutableStateOf(Sheet.None) }
    var cutClip by remember { mutableStateOf<Clip?>(null) }
    var textTarget by remember { mutableStateOf<Pair<String, Item?>?>(null) }
    val timeline = editor.timeline

    val pickVideo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) editor.import(uri, "main")
    }
    val pickOverlay = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) editor.import(uri, "overlay")
    }
    val pickAudio = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) editor.import(uri, "audio")
    }

    fun close() {
        if (timeline.media.isNotEmpty() && (timeline.dirty || editor.file == null)) editor.save()
        onClose()
    }
    BackHandler { if (sheet != Sheet.None) sheet = Sheet.None else close() }

    // Playback clock.
    LaunchedEffect(editor.playing) {
        var last = withFrameNanos { it }
        while (editor.playing) {
            val now = withFrameNanos { it }
            editor.advance((now - last) / 1e9)
            last = now
        }
    }
    // Nothing yet: ask for a first video, like CapCut.
    LaunchedEffect(Unit) {
        if (project == null) pickVideo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly))
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .systemBarsPadding(),
    ) {
        // Top bar: close, format, export.
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = ::close) { Icon(Icons.Filled.Close, "Close", tint = Color.White) }
            Spacer(Modifier.weight(1f))
            TextButton(onClick = { sheet = Sheet.Format }) {
                Text(timeline.aspect, color = Color.White)
            }
            Spacer(Modifier.weight(1f))
            Button(
                onClick = { sheet = Sheet.Export },
                enabled = timeline.duration > 0,
                colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Color.Black),
                shape = RoundedCornerShape(20.dp),
            ) { Text("Export", fontWeight = FontWeight.SemiBold) }
        }

        // Preview.
        Box(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .background(Color(0xFF0B0B0B)),
            contentAlignment = Alignment.Center,
        ) {
            val ratio = timeline.width.toFloat() / timeline.height.coerceAtLeast(1)
            Box(Modifier.aspectRatio(ratio).background(Color.Black)) {
                editor.preview?.let {
                    Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                }
            }
            editor.message?.let { message ->
                Text(
                    message,
                    color = Color.White,
                    fontSize = 13.sp,
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(8.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(Color(0xCC222222))
                        .clickable { editor.message = null }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }
        }

        // Transport.
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("${formatTime(editor.playhead)} / ${formatTime(timeline.duration)}", color = Color.Gray, fontSize = 12.sp)
            Spacer(Modifier.weight(1f))
            IconButton(onClick = editor::togglePlay) {
                Icon(if (editor.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Play", tint = Color.White, modifier = Modifier.size(32.dp))
            }
            Spacer(Modifier.weight(1f))
            IconButton(onClick = { editor.op("undo") }, enabled = timeline.canUndo) {
                Icon(Icons.AutoMirrored.Filled.Undo, "Undo", tint = if (timeline.canUndo) Color.White else Color.DarkGray)
            }
            IconButton(onClick = { editor.op("redo") }, enabled = timeline.canRedo) {
                Icon(Icons.AutoMirrored.Filled.Redo, "Redo", tint = if (timeline.canRedo) Color.White else Color.DarkGray)
            }
        }

        // Timeline.
        Box(Modifier.fillMaxWidth().background(Color(0xFF111111)).padding(vertical = 6.dp)) {
            TimelineView(
                editor,
                onAdd = { sheet = Sheet.AddMedia },
                onCut = { clip -> cutClip = clip; sheet = Sheet.Transition },
            )
        }

        // Tools: they change with what is selected.
        val clip = timeline.selectedClip
        val item = timeline.selectedText ?: timeline.selectedCaption
        val itemKind = if (timeline.selectedText != null) "text" else "caption"
        Row(
            Modifier
                .fillMaxWidth()
                .background(Color(0xFF111111))
                // A fresh scroll per mode, so each tool set starts at its first tool.
                .horizontalScroll(key(clip != null, item != null) { rememberScrollState() })
                .padding(horizontal = 8.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            when {
                clip != null -> {
                    Tool(Icons.AutoMirrored.Filled.ArrowBack, "Back") { editor.op("select", "kind" to "none") }
                    Tool(Icons.Filled.ContentCut, "Split") { editor.op("split", "at" to editor.playhead) }
                    Tool(Icons.Filled.Speed, "Speed") { sheet = Sheet.Speed }
                    if (clip.hasAudio) Tool(Icons.Filled.VolumeUp, "Volume") { sheet = Sheet.Volume }
                    if (clip.hasAudio) Tool(Icons.Filled.GraphicEq, "Fades") { sheet = Sheet.Fades }
                    if (timeline.main.any { it.id == clip.id } && clip.hasVideo) {
                        Tool(Icons.Filled.Crop, if (clip.fill) "Fit" else "Fill") { editor.op("fit", "id" to clip.id, "fill" to !clip.fill) }
                    }
                    timeline.laneOf(clip)?.takeIf { it.kind == "audio" }?.let { lane ->
                        Tool(Icons.Filled.LibraryMusic, if (lane.duck) "Duck: on" else "Duck") { editor.op("duck", "id" to lane.id, "on" to !lane.duck) }
                    }
                    Tool(Icons.Filled.Delete, "Delete") { editor.op("delete") }
                }
                item != null -> {
                    Tool(Icons.AutoMirrored.Filled.ArrowBack, "Back") { editor.op("select", "kind" to "none") }
                    Tool(Icons.Filled.Edit, "Edit") { textTarget = itemKind to item; sheet = Sheet.Text }
                    Tool(Icons.Filled.TextIncrease, "Bigger") { editor.op("style", "change" to "bigger") }
                    Tool(Icons.Filled.TextDecrease, "Smaller") { editor.op("style", "change" to "smaller") }
                    Tool(Icons.Filled.FormatBold, "Bold") { editor.op("style", "change" to "bold", "value" to !item.bold) }
                    listOf(0xFFFFFFL, 0xFFD60AL, 0xFF453AL, 0x32D74BL, 0x0A84FFL).forEach { color ->
                        Box(
                            Modifier
                                .padding(top = 10.dp, start = 4.dp, end = 4.dp)
                                .size(28.dp)
                                .clip(CircleShape)
                                .background(Color(0xFF000000 or color))
                                .clickable { editor.op("style", "change" to "color", "value" to color) },
                        )
                    }
                    Tool(Icons.Filled.Delete, "Delete") { editor.op("delete") }
                }
                else -> {
                    Tool(Icons.Filled.Edit, "Edit") {
                        timeline.main.firstOrNull { editor.playhead >= it.start && editor.playhead < it.end }
                            ?.let { editor.op("select", "kind" to "clip", "id" to it.id) }
                    }
                    Tool(Icons.Filled.LibraryMusic, "Audio") { pickAudio.launch("audio/*") }
                    Tool(Icons.Filled.Title, "Text") { textTarget = "new-text" to null; sheet = Sheet.Text }
                    Tool(Icons.Filled.AutoAwesome, "Captions") { sheet = Sheet.Captions }
                    Tool(Icons.Filled.ClosedCaption, "Caption") { textTarget = "new-caption" to null; sheet = Sheet.Text }
                    Tool(Icons.Filled.Layers, "Overlay") {
                        pickOverlay.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly))
                    }
                    Tool(Icons.Filled.AspectRatio, "Format") { sheet = Sheet.Format }
                }
            }
        }
    }

    if (sheet != Sheet.None) {
        Sheets(
            sheet = sheet,
            editor = editor,
            cutClip = cutClip,
            textTarget = textTarget,
            onPickVideo = { pickVideo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly)) },
            onPickAudio = { pickAudio.launch("audio/*") },
            onDismiss = { sheet = Sheet.None },
        )
    }
}

@Composable
private fun Tool(icon: ImageVector, label: String, onClick: () -> Unit) {
    Column(
        Modifier
            .width(64.dp)
            .clip(RoundedCornerShape(8.dp))
            .clickable(onClick = onClick)
            .padding(vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, label, tint = Color.White, modifier = Modifier.size(24.dp))
        Spacer(Modifier.height(4.dp))
        Text(label, color = Color.White, fontSize = 11.sp, maxLines = 1)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Sheets(
    sheet: Sheet,
    editor: Editor,
    cutClip: Clip?,
    textTarget: Pair<String, Item?>?,
    onPickVideo: () -> Unit,
    onPickAudio: () -> Unit,
    onDismiss: () -> Unit,
) {
    val timeline = editor.timeline
    val clip = timeline.selectedClip
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Color(0xFF161616)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 24.dp)) {
            when (sheet) {
                Sheet.Speed -> if (clip != null) {
                    Title("Speed")
                    // A log scale, so 1× sits in the middle of 0.25×–4×.
                    var position by remember(clip.id) { mutableFloatStateOf((ln(clip.speed) / ln(4.0)).toFloat()) }
                    val speed = 4.0.pow(position.toDouble())
                    Text("%.2f×".format(java.util.Locale.ROOT, speed), color = Color.White, fontSize = 20.sp)
                    Slider(
                        value = position,
                        onValueChange = { position = it },
                        valueRange = -1f..1f,
                        onValueChangeFinished = { editor.op("speed", "id" to clip.id, "value" to speed) },
                    )
                    Chips(listOf(0.25, 0.5, 1.0, 1.5, 2.0, 4.0).map { "${it}×" to it }, speed) {
                        position = (ln(it) / ln(4.0)).toFloat()
                        editor.op("speed", "id" to clip.id, "value" to it)
                    }
                    Hint("The voice keeps its pitch; the clip gets shorter when faster.")
                }
                Sheet.Volume -> if (clip != null) {
                    Title("Volume")
                    var volume by remember(clip.id) { mutableFloatStateOf(clip.volume.toFloat()) }
                    Text("${(volume * 100).toInt()}%", color = Color.White, fontSize = 20.sp)
                    Slider(volume, { volume = it }, valueRange = 0f..2f, onValueChangeFinished = { editor.op("volume", "id" to clip.id, "value" to volume) })
                }
                Sheet.Fades -> if (clip != null) {
                    Title("Sound fades")
                    val longest = (clip.duration / 2).coerceAtMost(10.0).toFloat()
                    var fadeIn by remember(clip.id) { mutableFloatStateOf(clip.fadeIn.toFloat()) }
                    var fadeOut by remember(clip.id) { mutableFloatStateOf(clip.fadeOut.toFloat()) }
                    val apply = { editor.op("fades", "id" to clip.id, "in" to fadeIn.toDouble(), "out" to fadeOut.toDouble()) }
                    Text("Fade in: %.1f s".format(java.util.Locale.ROOT, fadeIn), color = Color.White)
                    Slider(fadeIn, { fadeIn = it }, valueRange = 0f..longest, onValueChangeFinished = { apply() })
                    Text("Fade out: %.1f s".format(java.util.Locale.ROOT, fadeOut), color = Color.White)
                    Slider(fadeOut, { fadeOut = it }, valueRange = 0f..longest, onValueChangeFinished = { apply() })
                }
                Sheet.Text -> {
                    val (kind, item) = textTarget ?: ("new-text" to null)
                    Title(if (kind.contains("caption")) "Caption" else "Text")
                    var words by remember(item?.id) { mutableStateOf(item?.text ?: "") }
                    OutlinedTextField(words, { words = it }, Modifier.fillMaxWidth(), placeholder = { Text("Type here…") })
                    Spacer(Modifier.height(12.dp))
                    Button(onClick = {
                        when (kind) {
                            "new-text" -> editor.op("add_text", "at" to editor.playhead, "text" to words.ifBlank { "Text" })
                            "new-caption" -> editor.op("add_caption", "at" to editor.playhead, "text" to words.ifBlank { "Caption" })
                            else -> if (item != null) editor.op("set_text", "kind" to kind, "id" to item.id, "text" to words)
                        }
                        onDismiss()
                    }) { Text("Done") }
                }
                Sheet.Format -> {
                    Title("Format")
                    Chips(listOf("Original", "16:9", "9:16", "1:1", "4:5", "4:3").map { it to it }, timeline.aspect) {
                        editor.op("aspect", "value" to it)
                    }
                    Hint("9:16 for TikTok, Reels and Shorts.")
                }
                Sheet.Transition -> if (cutClip != null) {
                    Title("Transition")
                    val current = timeline.main.firstOrNull { it.id == cutClip.id }?.transition ?: "none"
                    Chips(listOf("None" to "none", "Dissolve" to "dissolve", "Fade" to "fade", "Wipe" to "wipe", "Slide" to "slide"), current) {
                        editor.op("transition", "id" to cutClip.id, "kind" to it, "duration" to 0.6)
                    }
                }
                Sheet.AddMedia -> {
                    Title("Add")
                    Button(onClick = { onDismiss(); onPickVideo() }, Modifier.fillMaxWidth()) { Text("Video to the main track") }
                    Spacer(Modifier.height(8.dp))
                    Button(onClick = { onDismiss(); onPickAudio() }, Modifier.fillMaxWidth()) { Text("Music or sound") }
                }
                Sheet.Export -> ExportSheet(editor, onDismiss)
                Sheet.Captions -> CaptionsSheet(editor, onDismiss)
                Sheet.None -> {}
            }
        }
    }
}

@Composable
private fun ExportSheet(editor: Editor, onDismiss: () -> Unit) {
    var resolution by remember { mutableStateOf("1080p") }
    var fps by remember { mutableStateOf(0) }
    var quality by remember { mutableStateOf("recommended") }
    var progress by remember { mutableStateOf<Float?>(null) }
    var result by remember { mutableStateOf<String?>(null) }
    var unsaved by remember { mutableStateOf(false) }
    fun publish(): String {
        unsaved = !editor.publishExport()
        return if (unsaved) "Could not save to the gallery" else "Saved to your gallery (Movies/OpenCut)"
    }
    Title("Export")
    if (progress == null && result == null) {
        Label("Resolution")
        Chips(listOf("720p" to "720p", "1080p" to "1080p", "2K" to "1440p", "4K" to "2160p"), resolution) { resolution = it }
        Label("Frame rate")
        Chips(listOf("Same" to 0, "24" to 24, "30" to 30, "60" to 60), fps) { fps = it }
        Label("Quality")
        Chips(listOf("Smaller" to "smaller", "Recommended" to "recommended", "Higher" to "higher"), quality) { quality = it }
        Spacer(Modifier.height(12.dp))
        Button(
            onClick = { editor.startExport(resolution, fps, quality); progress = 0f },
            Modifier.fillMaxWidth(),
            colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Color.Black),
        ) { Text("Export to gallery") }
    }
    progress?.let { p ->
        Text("Exporting… ${(p * 100).toInt()}%", color = Color.White)
        LinearProgressIndicator(progress = { p }, modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp))
        TextButton(onClick = { editor.cancelJobs() }) { Text("Cancel") }
        LaunchedEffect(Unit) {
            while (true) {
                delay(250)
                val status = editor.exportStatus() ?: break
                progress = status.first
                if (status.second) {
                    result = status.third?.let { "Export failed: $it" }
                        ?: publish()
                    editor.clearJobs()
                    progress = null
                    break
                }
            }
        }
    }
    result?.let {
        Text(it, color = Color.White)
        Spacer(Modifier.height(8.dp))
        if (unsaved) TextButton(onClick = { result = publish() }) { Text("Try again") }
        Button(onClick = onDismiss) { Text("Done") }
    }
}

@Composable
private fun CaptionsSheet(editor: Editor, onDismiss: () -> Unit) {
    var language by remember { mutableStateOf(java.util.Locale.getDefault().language.takeIf { it in listOf("pt", "en", "es", "fr", "de", "it") } ?: "auto") }
    var quality by remember { mutableStateOf("fast") }
    var source by remember { mutableStateOf("all") }
    var status by remember { mutableStateOf<CaptionsStatus?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    Title("Auto captions")
    val current = status
    if (current == null) {
        Label("Spoken language")
        Chips(listOf("Auto" to "auto", "Português" to "pt", "English" to "en", "Español" to "es", "Français" to "fr", "Deutsch" to "de", "Italiano" to "it"), language) { language = it }
        Label("Model (downloads once)")
        Chips(
            listOf("fast" to "Faster · 82 MB", "better" to "Better · 264 MB", "best" to "Best · 539 MB").map { (key, name) ->
                (if (Engine.modelDownloaded(key)) "$name ✓" else name) to key
            },
            quality,
        ) { quality = it }
        Label("Listen to")
        val selected = editor.timeline.selectedClip
        Chips(listOfNotNull("All tracks" to "all", "Main track" to "main", selected?.let { "Selected clip" to it.id.toString() }), source) { source = it }
        error?.let { Text(it, color = Color(0xFFFF6B6B)) }
        Spacer(Modifier.height(12.dp))
        Button(onClick = {
            val problem = editor.startCaptions(quality, language, source)
            if (problem.isEmpty()) status = CaptionsStatus("starting", 0f, false, null) else error = problem
        }, Modifier.fillMaxWidth()) { Text("Generate") }
    } else {
        val stage = when (current.stage) {
            "downloading" -> "Downloading the model"
            "reading" -> "Reading the sound"
            "listening" -> "Listening"
            else -> "Working"
        }
        if (!current.done) {
            Text("$stage… ${(current.progress * 100).toInt()}%", color = Color.White)
            LinearProgressIndicator(progress = { current.progress }, modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp))
            TextButton(onClick = { editor.cancelJobs() }) { Text("Cancel") }
        } else {
            Text(current.error ?: "Captions added. Undo brings the old ones back.", color = Color.White)
            Button(onClick = { editor.clearJobs(); onDismiss() }) { Text("Done") }
        }
        LaunchedEffect(current.done) {
            while (status?.done == false) {
                delay(300)
                status = editor.captionsStatus() ?: break
            }
        }
    }
}

@Composable private fun Title(text: String) = Text(text, color = Color.White, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(bottom = 12.dp))
@Composable private fun Label(text: String) = Text(text, color = Color.Gray, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp, bottom = 4.dp))
@Composable private fun Hint(text: String) = Text(text, color = Color.Gray, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))

@Composable
private fun <T> Chips(options: List<Pair<String, T>>, selected: T, onSelect: (T) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        options.forEach { (label, value) ->
            FilterChip(selected = value == selected, onClick = { onSelect(value) }, label = { Text(label) })
        }
    }
}
