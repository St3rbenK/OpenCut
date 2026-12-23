package app.opencut.android.preview

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.round
import kotlin.math.sin

// Boxes that may be turned, in pixels of the preview's frame, and what
// dragging them settles on. As the desktop's panels/preview/geometry.rs.

/** A rectangle turned around its center, in degrees clockwise. */
internal data class Area(val center: Offset, val size: Size, val rotation: Float) {
    private val radians get() = rotation * PI.toFloat() / 180

    /** A point measured from the center, turned back. */
    fun local(spot: Offset): Offset {
        val (x, y) = spot - center
        val (sin, cos) = sin(radians) to cos(radians)
        return Offset(x * cos + y * sin, y * cos - x * sin)
    }

    /** The other way: a point of the box, in the frame. */
    fun spot(local: Offset): Offset {
        val (sin, cos) = sin(radians) to cos(radians)
        return center + Offset(local.x * cos - local.y * sin, local.x * sin + local.y * cos)
    }

    /** Top left, top right, bottom right, bottom left, before turning. */
    fun corners(): List<Offset> {
        val (w, h) = size.width / 2 to size.height / 2
        return listOf(Offset(-w, -h), Offset(w, -h), Offset(w, h), Offset(-w, h)).map(::spot)
    }

    /** The middles of its sides: top, right, bottom, left. */
    fun sides(): List<Offset> {
        val (w, h) = size.width / 2 to size.height / 2
        return listOf(Offset(0f, -h), Offset(w, 0f), Offset(0f, h), Offset(-w, 0f)).map(::spot)
    }

    fun contains(spot: Offset, slop: Float = 0f): Boolean {
        val (x, y) = local(spot)
        return abs(x) <= size.width / 2 + slop && abs(y) <= size.height / 2 + slop
    }

    /** How far it reaches from its center, across and down. */
    fun reach(): Offset {
        val (sin, cos) = abs(sin(radians)) to abs(cos(radians))
        val (w, h) = size.width / 2 to size.height / 2
        return Offset(w * cos + h * sin, w * sin + h * cos)
    }

    val surface get() = size.width * size.height
}

/** Lines something lined up with, down the frame at [x] and across it at [y]. */
internal data class Guides(val x: Float? = null, val y: Float? = null)

/**
 * Moves a center so that the thing sits in the middle of the frame or
 * against its edges, if it nearly does, with the lines to show for it.
 */
internal fun settle(center: Offset, reach: Offset, frame: Size, slack: Float): Pair<Offset, Guides> {
    fun along(center: Float, reach: Float, frame: Float): Pair<Float, Float>? =
        listOf(frame / 2 to frame / 2, reach to 0f, frame - reach to frame)
            .filter { abs(it.first - center) <= slack }
            .minByOrNull { abs(it.first - center) }
    val x = along(center.x, reach.x, frame.width)
    val y = along(center.y, reach.y, frame.height)
    return Offset(x?.first ?: center.x, y?.first ?: center.y) to Guides(x?.second, y?.second)
}

/** Settles on eighths of a turn nearby. */
internal fun settleTurn(degrees: Float): Float {
    val near = round(degrees / 45) * 45
    return if (abs(near - degrees) <= 3) near else degrees
}

/** Full size is easy to come back to. */
internal fun settleScale(scale: Float): Float = if (abs(scale - 1) < 0.03f) 1f else scale

/** The way from one angle to another, the short way round. */
internal fun turnBetween(from: Float, to: Float): Float = (to - from + 180).mod(360f) - 180
