package app.opencut.android

import android.graphics.Bitmap
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The Rust editing engine (apps/android/rust), shared with the desktop app. */
object Engine {
    init {
        System.loadLibrary("c++_shared")
        System.loadLibrary("avutil")
        System.loadLibrary("swresample")
        System.loadLibrary("swscale")
        System.loadLibrary("avcodec")
        System.loadLibrary("avformat")
        System.loadLibrary("opencut")
    }

    @JvmStatic external fun init(dataDir: String, version: String)
    @JvmStatic external fun create(): Long
    @JvmStatic external fun destroy(handle: Long)
    @JvmStatic external fun command(handle: Long, json: String): String
    @JvmStatic external fun renderFrame(handle: Long, time: Double, maxWidth: Int, maxHeight: Int): ByteArray?
    @JvmStatic external fun thumbnail(handle: Long, media: Long, width: Int, height: Int): ByteArray?
    @JvmStatic external fun waveform(handle: Long, media: Long): FloatArray
    @JvmStatic external fun audioStart(handle: Long, time: Double, rate: Int): Long
    @JvmStatic external fun audioNext(audio: Long): FloatArray
    @JvmStatic external fun audioStop(audio: Long)
    @JvmStatic external fun exportStart(handle: Long, path: String, resolution: String, fps: Int, quality: String)
    @JvmStatic external fun exportStatus(handle: Long): String
    @JvmStatic external fun cancelJobs(handle: Long)
    @JvmStatic external fun clearJobs(handle: Long)
    @JvmStatic external fun captionsStart(handle: Long, quality: String, language: String, source: String): String
    @JvmStatic external fun captionsStatus(handle: Long): String
    @JvmStatic external fun modelDownloaded(quality: String): Boolean

    /** Pictures come back as width, height (little-endian) and RGBA. */
    fun toBitmap(bytes: ByteArray?): Bitmap? {
        if (bytes == null || bytes.size < 8) return null
        val header = ByteBuffer.wrap(bytes, 0, 8).order(ByteOrder.LITTLE_ENDIAN)
        val width = header.int
        val height = header.int
        if (width <= 0 || height <= 0) return null
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(bytes, 8, width * height * 4))
        return bitmap
    }
}
