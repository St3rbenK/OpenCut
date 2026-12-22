package app.opencut.android

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

/** One open project: the engine session plus playback and preview. */
class Editor(private val context: Context, private val scope: CoroutineScope) {
    private val handle = Engine.create()
    var timeline by mutableStateOf(Timeline())
        private set
    var playhead by mutableDoubleStateOf(0.0)
    var playing by mutableStateOf(false)
        private set
    var preview by mutableStateOf<Bitmap?>(null)
        private set
    var message by mutableStateOf<String?>(null)
    var file: File? = null
        private set

    private val thumbnails = mutableMapOf<Long, Bitmap?>()
    private val waveforms = mutableMapOf<Long, FloatArray>()
    private val frames = Channel<Double>(Channel.CONFLATED)
    private var audioThread: Thread? = null
    @Volatile private var audioRunning = false

    // Preview frames render off the main thread; only the newest
    // request is served, so scrubbing never falls behind.
    private val renderJob = scope.launch(Dispatchers.Default) {
        for (time in frames) {
            val bitmap = Engine.toBitmap(Engine.renderFrame(handle, time, 720, 720))
            withContext(Dispatchers.Main) { preview = bitmap }
        }
    }

    init {
        run(JSONObject().put("op", "state"))
    }

    /** Sends a command; the new timeline comes back. */
    fun run(command: JSONObject) {
        val result = parseTimeline(Engine.command(handle, command.toString()), timeline)
        timeline = result.copy(error = null)
        result.error?.let { message = it }
        playhead = playhead.coerceIn(0.0, timeline.duration)
        refresh()
    }

    fun op(name: String, vararg fields: Pair<String, Any?>) {
        val command = JSONObject().put("op", name)
        for ((key, value) in fields) command.put(key, value)
        run(command)
    }

    fun refresh() {
        frames.trySend(playhead)
    }

    fun seek(time: Double) {
        playhead = time.coerceIn(0.0, timeline.duration.coerceAtLeast(0.0))
        if (playing) startAudio()
        refresh()
    }

    fun thumbnail(media: Long): Bitmap? =
        thumbnails.getOrPut(media) { Engine.toBitmap(Engine.thumbnail(handle, media, 160, 160)) }

    fun waveform(media: Long): FloatArray = waveforms.getOrPut(media) { Engine.waveform(handle, media) }

    // --- Playback --------------------------------------------------------

    fun togglePlay() = if (playing) pause() else play()

    fun play() {
        if (timeline.duration <= 0.0) return
        if (playhead >= timeline.duration - 0.05) playhead = 0.0
        playing = true
        startAudio()
    }

    fun pause() {
        playing = false
        stopAudio()
    }

    /** Called every frame while playing, with seconds elapsed. */
    fun advance(seconds: Double) {
        if (!playing) return
        val next = playhead + seconds
        if (next >= timeline.duration) {
            playhead = timeline.duration
            pause()
        } else {
            playhead = next
        }
        refresh()
    }

    private fun startAudio() {
        stopAudio()
        val rate = 48_000
        val audio = Engine.audioStart(handle, playhead, rate)
        audioRunning = true
        audioThread = Thread {
            val track = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                        .build(),
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                        .setSampleRate(rate)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                        .build(),
                )
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(rate * 2 * 4 / 4)
                .build()
            track.play()
            try {
                while (audioRunning) {
                    val chunk = Engine.audioNext(audio)
                    if (chunk.isEmpty()) break
                    track.write(chunk, 0, chunk.size, AudioTrack.WRITE_BLOCKING)
                }
            } finally {
                track.pause()
                track.flush()
                track.release()
                Engine.audioStop(audio)
            }
        }.also { it.start() }
    }

    private fun stopAudio() {
        audioRunning = false
        audioThread?.join(500)
        audioThread = null
    }

    // --- Files -----------------------------------------------------------

    /** Copies a picked file into the app's storage (the engine reads plain paths) and imports it. */
    fun import(uri: Uri, target: String) {
        scope.launch {
            message = "Importing…"
            val copied = withContext(Dispatchers.IO) { copyIn(uri) }
            if (copied == null) {
                message = "Could not read that file"
                return@launch
            }
            op("import", "path" to copied.absolutePath, "target" to target, "at" to playhead)
            if (message == "Importing…") message = null
        }
    }

    private fun copyIn(uri: Uri): File? = runCatching {
        val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
            ?: "media-${System.currentTimeMillis()}"
        val folder = File(context.filesDir, "media").apply { mkdirs() }
        val target = File(folder, "${System.currentTimeMillis()}-$name")
        context.contentResolver.openInputStream(uri)!!.use { input ->
            target.outputStream().use { output -> input.copyTo(output) }
        }
        target
    }.getOrNull()

    fun save() {
        val target = file ?: File(projectsDir(context), "Project ${System.currentTimeMillis()}.opencut")
        op("save", "path" to target.absolutePath)
        file = target
    }

    fun open(project: File) {
        op("open", "path" to project.absolutePath)
        file = project
        thumbnails.clear()
        waveforms.clear()
    }

    // --- Export and captions ----------------------------------------------

    fun startExport(resolution: String, fps: Int, quality: String) {
        pause()
        val out = File(context.cacheDir, "export-${System.currentTimeMillis()}.mp4")
        Engine.exportStart(handle, out.absolutePath, resolution, fps, quality)
        exportFile = out
    }

    private var exportFile: File? = null

    /** (progress, done, error) of the running export, or null. */
    fun exportStatus(): Triple<Float, Boolean, String?>? {
        val json = Engine.exportStatus(handle)
        if (json.isEmpty()) return null
        val o = JSONObject(json)
        return Triple(o.optDouble("progress").toFloat(), o.optBoolean("done"), o.optString("error").takeIf { !o.isNull("error") })
    }

    /** Moves the finished export into the gallery (Movies/OpenCut). On failure the file stays, to try again. */
    fun publishExport(): Boolean {
        val source = exportFile ?: return false
        Engine.clearJobs(handle)
        val name = "OpenCut ${System.currentTimeMillis()}.mp4"
        val resolver = context.contentResolver
        var uri: Uri? = null
        val ok = runCatching {
            val values = ContentValues().apply {
                put(MediaStore.Video.Media.DISPLAY_NAME, name)
                put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
                put(MediaStore.Video.Media.RELATIVE_PATH, "${Environment.DIRECTORY_MOVIES}/OpenCut")
            }
            val entry = resolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values)!!
            uri = entry
            resolver.openOutputStream(entry)!!.use { out -> source.inputStream().use { it.copyTo(out) } }
        }.isSuccess
        if (ok) {
            source.delete()
            exportFile = null
        } else {
            // Don't leave a half-copied video in the gallery.
            uri?.let { runCatching { resolver.delete(it, null, null) } }
        }
        return ok
    }

    fun cancelJobs() = Engine.cancelJobs(handle)
    fun clearJobs() = Engine.clearJobs(handle)

    fun startCaptions(quality: String, language: String, source: String): String =
        Engine.captionsStart(handle, quality, language, source)

    /** (stage, progress, done, error) of auto captions, or null. Applies them when done. */
    fun captionsStatus(): CaptionsStatus? {
        val json = Engine.captionsStatus(handle)
        if (json.isEmpty()) return null
        val o = JSONObject(json)
        val status = CaptionsStatus(
            o.optString("stage"),
            o.optDouble("progress").toFloat(),
            o.optBoolean("done"),
            o.optString("error").takeIf { !o.isNull("error") },
        )
        if (status.done) run(JSONObject().put("op", "state"))
        return status
    }

    fun close() {
        pause()
        frames.cancel()
        renderJob.cancel()
        // A frame may still be rendering: free the engine once it returns.
        // Every other call with the handle runs on the main thread, and
        // exports, captions and playback work on their own copies.
        renderJob.invokeOnCompletion { Engine.destroy(handle) }
    }
}

data class CaptionsStatus(val stage: String, val progress: Float, val done: Boolean, val error: String?)

fun projectsDir(context: Context): File = File(context.filesDir, "projects").apply { mkdirs() }
