package app.opencut.android

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val STRIP_HEIGHT = 80
private const val THUMBNAIL_SIZE = 160
private const val TEXT_WIDTH = 232
private const val TEXT_HEIGHT = 116
/** About 10 MB of them: more cards than any panel shows. */
private const val TEXTS_KEPT = 100

/**
 * Thumbnails, filmstrips and waveforms of the library, read in the
 * background when first asked for. Whoever reads one while composing or
 * drawing is called again once it is there. Files are told apart by path:
 * undoing an import frees its id for another file.
 */
class Pictures(private val handle: Long, private val scope: CoroutineScope) {
    private val thumbnails = mutableStateMapOf<String, Bitmap>()
    private val waveforms = mutableStateMapOf<String, FloatArray>()
    private val strips = mutableStateMapOf<String, Strip>()
    private val texts = LruCache<String, Bitmap>(TEXTS_KEPT)
    private val asked = mutableMapOf<String, Job>()

    // A few at a time: scrubbing needs the processor too.
    private val reading = Dispatchers.IO.limitedParallelism(2)

    private class Strip(val step: Double, count: Int) {
        val pictures = arrayOfNulls<Bitmap>(count)
        var read by mutableIntStateOf(0)
    }

    fun thumbnail(media: Media): Bitmap? = thumbnails[media.path] ?: null.also {
        if (media.hasVideo) ask("thumbnail", media) {
            val bitmap = withContext(reading) {
                Engine.toBitmap(Engine.thumbnail(handle, media.id, THUMBNAIL_SIZE, THUMBNAIL_SIZE))
            }
            if (bitmap != null) thumbnails[media.path] = bitmap
        }
    }

    /** A text in some style, see `Editor.textPicture`. Out of the queue as soon as nobody waits for it. */
    suspend fun text(request: String): Bitmap? = texts[request]
        ?: withContext(reading) { Engine.toBitmap(Engine.textPicture(request, TEXT_WIDTH, TEXT_HEIGHT)) }
            ?.also { texts.put(request, it) }

    fun waveform(media: Media): FloatArray = waveforms[media.path] ?: FloatArray(0).also {
        if (media.hasAudio) ask("waveform", media) {
            waveforms[media.path] = withContext(reading) { Engine.waveform(handle, media.id) }
        }
    }

    /** The picture nearest to [time] of those read so far, or the thumbnail. */
    fun filmstrip(media: Media, time: Double): Bitmap? {
        if (media.still) return thumbnail(media)
        val strip = strips[media.path]
        if (strip == null) {
            if (media.hasVideo) ask("strip", media) { readStrip(media) }
            return thumbnail(media)
        }
        // Read, so that new pictures draw the reader again.
        if (strip.read == 0) return thumbnail(media)
        val wanted = (time / strip.step).toInt().coerceIn(0, strip.pictures.lastIndex)
        return (wanted downTo 0).firstNotNullOfOrNull { strip.pictures[it] }
            ?: (wanted..strip.pictures.lastIndex).firstNotNullOfOrNull { strip.pictures[it] }
    }

    private suspend fun readStrip(media: Media) = withContext(reading) {
        val source = Engine.filmstripStart(handle, media.id, STRIP_HEIGHT)
        if (source == 0L) return@withContext
        try {
            val step = Engine.filmstripStep(source)
            val strip = Strip(step, kotlin.math.ceil(media.duration / step).toInt().coerceAtLeast(1))
            withContext(Dispatchers.Main) { strips[media.path] = strip }
            while (isActive) {
                val bytes = Engine.filmstripNext(source) ?: break
                val index = ByteBuffer.wrap(bytes, 0, 4).order(ByteOrder.LITTLE_ENDIAN).int
                // Half the memory; nobody sees the difference this small.
                val picture = Engine.toBitmap(bytes, 4)?.copy(Bitmap.Config.RGB_565, false) ?: continue
                withContext(Dispatchers.Main) {
                    if (index in strip.pictures.indices) {
                        strip.pictures[index] = picture
                        strip.read++
                    }
                }
            }
        } finally {
            Engine.filmstripStop(source)
        }
    }

    private fun ask(what: String, media: Media, read: suspend () -> Unit) {
        // Tried once: a file that can't be read won't get better.
        if (media.missing || !scope.isActive) return
        asked.getOrPut("$what ${media.path}") { scope.launch { read() } }
    }

    fun stop() = asked.values.forEach { it.cancel() }

    /** Another project: forget the old one's. */
    fun clear() {
        stop()
        asked.clear()
        thumbnails.clear()
        waveforms.clear()
        strips.clear()
        texts.evictAll()
    }
}
