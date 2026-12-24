package app.opencut.android

import android.annotation.SuppressLint
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import kotlin.concurrent.thread
import kotlin.math.abs

private const val RATE = 48_000

/** Plays the timeline's sound from a moment on, on its own thread, until [stop]. [muted] keeps the time in silence. */
class SoundPlayer(handle: Long, from: Double, private val muted: Boolean = false) {
    @Volatile private var running = true
    @Volatile private var track: AudioTrack? = null

    /** Whether sound is coming out, or there is none left: the playhead may move. */
    @Volatile var started = false
        private set

    private val worker = thread(name = "playback") {
        val audio = Engine.audioStart(handle, from, RATE)
        try {
            if (running) play(audio)
        } finally {
            started = true
            Engine.audioStop(audio)
        }
    }

    private fun play(audio: Long) {
        val output = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                    .setSampleRate(RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(RATE * 2 * 4 / 4)
            .build()
        track = output
        if (muted) output.setVolume(0f)
        try {
            output.play()
            var written = 0L
            while (running) {
                val chunk = Engine.audioNext(audio)
                if (chunk.isEmpty()) break
                written += output.write(chunk, 0, chunk.size, AudioTrack.WRITE_BLOCKING).coerceAtLeast(0) / 2
                started = true
            }
            // Lets what is in the buffer be heard: a quarter of a second.
            if (running) output.stop()
            var waits = 0
            while (running && output.playbackHeadPosition < written && waits++ < 20) Thread.sleep(20)
        } finally {
            track = null
            if (!running) runCatching { output.pause(); output.flush() }
            output.release()
        }
    }

    /** Silence at once; the thread ends by itself. */
    fun stop() {
        running = false
        // It may have been released just now.
        runCatching { track?.pause() }
    }

    val isAlive get() = worker.isAlive

    fun join() = worker.join()
}

/** Records the microphone into a WAV of the engine's. Needs RECORD_AUDIO. */
class VoiceRecorder(private val onProgress: (seconds: Double, level: Float) -> Unit, private val onEnd: () -> Unit) {
    @Volatile private var running = true
    @Volatile var seconds = 0.0
        private set
    /** Its file, once [finish] returned. */
    private var path = ""
    @Volatile private var keep = true

    // Asked for here, so that a refusal shows before anything plays.
    @SuppressLint("MissingPermission")
    private val input: AudioRecord = run {
        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
            .setSampleRate(RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .build()
        val least = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_FLOAT)
        val record = AudioRecord.Builder()
            .setAudioSource(MediaRecorder.AudioSource.MIC)
            .setAudioFormat(format)
            .setBufferSizeInBytes(maxOf(least, RATE * 4 / 2))
            .build()
        record.startRecording()
        if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
            record.release()
            error("the microphone is busy")
        }
        record
    }

    private val worker = thread(name = "voice-over") {
        val file = Engine.recordStart(RATE, 1)
        try {
            if (file != 0L) record(file)
        } finally {
            runCatching { input.stop() }
            input.release()
            if (file != 0L) path = Engine.recordStop(file, keep)
        }
        // Unplugged, or the disk is full.
        if (running) onEnd()
    }

    private fun record(file: Long) {
        val chunk = FloatArray(RATE / 20)
        var level = 0f
        while (running) {
            val count = input.read(chunk, 0, chunk.size, AudioRecord.READ_BLOCKING)
            if (count < 0) break
            if (count == 0) continue
            if (!Engine.recordWrite(file, chunk, count)) break
            seconds += count.toDouble() / RATE
            var peak = 0f
            for (index in 0 until count) peak = maxOf(peak, abs(chunk[index]))
            // Up at once, down slowly, to be readable.
            level = maxOf(peak.coerceAtMost(1f), level * 0.8f)
            onProgress(seconds, level)
        }
    }

    /** Ends the recording and waits for its file: call it off the main thread. "" when there is none. */
    fun finish(keep: Boolean): String {
        this.keep = keep
        running = false
        worker.join()
        return path
    }
}
