package app.opencut.android

import org.json.JSONArray
import org.json.JSONObject

/** The timeline as the engine reports it after every command. */
data class Timeline(
    val duration: Double = 0.0,
    val width: Int = 1920,
    val height: Int = 1080,
    val aspect: String = "Original",
    val selected: Long? = null,
    val canUndo: Boolean = false,
    val canRedo: Boolean = false,
    val dirty: Boolean = false,
    val main: List<Clip> = emptyList(),
    val lanes: List<Lane> = emptyList(),
    val captions: List<Item> = emptyList(),
    val texts: List<Item> = emptyList(),
    val media: List<Media> = emptyList(),
    val error: String? = null,
) {
    val allClips: List<Clip> get() = main + lanes.flatMap { it.clips }
    val selectedClip: Clip? get() = allClips.firstOrNull { it.id == selected }
    val selectedCaption: Item? get() = captions.firstOrNull { it.selected }
    val selectedText: Item? get() = texts.firstOrNull { it.selected }
    fun laneOf(clip: Clip): Lane? = lanes.firstOrNull { lane -> lane.clips.any { it.id == clip.id } }
}

data class Clip(
    val id: Long,
    val media: Long,
    val name: String,
    val start: Double,
    val duration: Double,
    val sourceStart: Double,
    val speed: Double,
    val volume: Double,
    val fadeIn: Double,
    val fadeOut: Double,
    val fill: Boolean = false,
    val hasVideo: Boolean = true,
    val hasAudio: Boolean = true,
    val transition: String? = null,
) {
    val end get() = start + duration
}

data class Lane(val id: Long, val kind: String, val muted: Boolean, val duck: Boolean, val clips: List<Clip>)

data class Item(
    val id: Long,
    val start: Double,
    val end: Double,
    val text: String,
    val selected: Boolean,
    val color: Long,
    val bold: Boolean,
)

data class Media(val id: Long, val name: String, val duration: Double, val hasVideo: Boolean, val hasAudio: Boolean)

private fun <T> JSONArray?.map(transform: (JSONObject) -> T): List<T> =
    if (this == null) emptyList() else (0 until length()).map { transform(getJSONObject(it)) }

private fun clip(o: JSONObject) = Clip(
    id = o.getLong("id"),
    media = o.getLong("media"),
    name = o.optString("name"),
    start = o.getDouble("start"),
    duration = o.getDouble("duration"),
    sourceStart = o.optDouble("source_start", 0.0),
    speed = o.optDouble("speed", 1.0),
    volume = o.optDouble("volume", 1.0),
    fadeIn = o.optDouble("fade_in", 0.0),
    fadeOut = o.optDouble("fade_out", 0.0),
    fill = o.optBoolean("fill", false),
    hasVideo = o.optBoolean("has_video", true),
    hasAudio = o.optBoolean("has_audio", true),
    transition = o.optJSONObject("transition")?.optString("kind"),
)

private fun item(o: JSONObject) = Item(
    id = o.getLong("id"),
    start = o.getDouble("start"),
    end = o.getDouble("end"),
    text = o.optString("text"),
    selected = o.optBoolean("selected"),
    color = o.optLong("color", 0xFFFFFF),
    bold = o.optBoolean("bold"),
)

fun parseTimeline(json: String, previous: Timeline = Timeline()): Timeline {
    val o = JSONObject(json)
    if (o.has("error")) return previous.copy(error = o.getString("error"))
    val size = o.optJSONArray("size")
    return Timeline(
        duration = o.optDouble("duration", 0.0),
        width = size?.optInt(0) ?: 1920,
        height = size?.optInt(1) ?: 1080,
        aspect = o.optString("aspect", "Original"),
        selected = if (o.isNull("selected")) null else o.optLong("selected"),
        canUndo = o.optBoolean("can_undo"),
        canRedo = o.optBoolean("can_redo"),
        dirty = o.optBoolean("dirty"),
        main = o.optJSONArray("main").map(::clip),
        lanes = o.optJSONArray("lanes").map { lane ->
            Lane(
                id = lane.getLong("id"),
                kind = lane.optString("kind"),
                muted = lane.optBoolean("muted"),
                duck = lane.optBoolean("duck"),
                clips = lane.optJSONArray("clips").map(::clip),
            )
        },
        captions = o.optJSONArray("captions").map(::item),
        texts = o.optJSONArray("texts").map(::item),
        media = o.optJSONArray("media").map { m ->
            Media(m.getLong("id"), m.optString("name"), m.optDouble("duration"), m.optBoolean("has_video"), m.optBoolean("has_audio"))
        },
    )
}

fun formatTime(seconds: Double): String {
    val tenths = (seconds.coerceAtLeast(0.0) * 10).toLong()
    return "%02d:%02d.%d".format(tenths / 600, (tenths / 10) % 60, tenths % 10)
}
