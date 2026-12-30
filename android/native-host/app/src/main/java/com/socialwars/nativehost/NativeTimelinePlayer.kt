package com.socialwars.nativehost

import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.max

internal data class TimelineAffine(
    val a: Double = 1.0,
    val b: Double = 0.0,
    val c: Double = 0.0,
    val d: Double = 1.0,
    val tx: Double = 0.0,
    val ty: Double = 0.0
) {
    fun then(child: TimelineAffine): TimelineAffine = TimelineAffine(
        a = a * child.a + c * child.b,
        b = b * child.a + d * child.b,
        c = a * child.c + c * child.d,
        d = b * child.c + d * child.d,
        tx = a * child.tx + c * child.ty + tx,
        ty = b * child.tx + d * child.ty + ty
    )

    fun point(x: Double, y: Double): Pair<Double, Double> =
        Pair(a * x + c * y + tx, b * x + d * y + ty)
}

internal data class TimelineColorTransform(
    val multiply: FloatArray = floatArrayOf(1f, 1f, 1f, 1f),
    val add: FloatArray = floatArrayOf(0f, 0f, 0f, 0f)
) {
    fun then(child: TimelineColorTransform): TimelineColorTransform {
        val nextMultiply = FloatArray(4) { multiply[it] * child.multiply[it] }
        val nextAdd = FloatArray(4) { add[it] + multiply[it] * child.add[it] }
        return TimelineColorTransform(nextMultiply, nextAdd)
    }

    companion object { val IDENTITY = TimelineColorTransform() }
}

internal data class TimelineBitmapInstance(
    val characterId: Int,
    val transform: TimelineAffine,
    val colorTransform: TimelineColorTransform = TimelineColorTransform.IDENTITY
)

/**
 * Plays the imported, non-ActionScript SWF display list.
 * Sprite timelines are evaluated independently and loop at their declared frame count.
 */
internal class NativeTimelinePlayer private constructor(
    private val root: JSONObject,
    private val sprites: Map<Int, JSONObject>,
    private val frameRate: Double,
    val sourceSha256: String
) {
    private val rootFrameCount = root.optInt("frame_count", 0)
    val playbackDurationNanos: Long
        get() {
            val largestNestedTimeline = sprites.values.maxOfOrNull {
                it.optInt("frame_count", 0)
            } ?: 0
            val frames = max(rootFrameCount, largestNestedTimeline).coerceAtLeast(1)
            val estimate = (frames.toDouble() / frameRate.coerceAtLeast(1.0) * 1_000_000_000.0).toLong()
            return estimate.coerceIn(450_000_000L, 3_000_000_000L)
        }
    private var cachedElapsedFrame = -1L
    private var cachedInstances: List<TimelineBitmapInstance> = emptyList()

    fun frameAt(elapsedNanos: Long): List<TimelineBitmapInstance> {
        if (rootFrameCount <= 0) return emptyList()
        val seconds = max(0L, elapsedNanos) / 1_000_000_000.0
        // Keep the absolute elapsed frame as well as the wrapped root frame. A SWF
        // can have a one-frame root timeline while nested sprites continue animating.
        val elapsedFrame = (seconds * frameRate).toLong() + 1L
        if (elapsedFrame == cachedElapsedFrame) return cachedInstances
        val rootFrame = ((elapsedFrame - 1L) % rootFrameCount).toInt() + 1
        val output = ArrayList<TimelineBitmapInstance>()
        collect(
            root, rootFrame, TimelineAffine(), output, 0,
            absoluteFrame = elapsedFrame,
            timelineStartFrame = 1L
        )
        cachedElapsedFrame = elapsedFrame
        cachedInstances = output
        return cachedInstances
    }

    private data class DisplayEntry(
        val characterId: Int?,
        val transform: TimelineAffine,
        val colorTransform: TimelineColorTransform,
        val visible: Boolean,
        val startFrame: Int
    )

    private fun collect(
        timeline: JSONObject,
        targetFrame: Int,
        parent: TimelineAffine,
        output: MutableList<TimelineBitmapInstance>,
        recursionDepth: Int,
        parentColor: TimelineColorTransform = TimelineColorTransform.IDENTITY,
        absoluteFrame: Long,
        timelineStartFrame: Long
    ) {
        if (recursionDepth >= MAX_RECURSION) return
        val frames = timeline.optJSONArray("frames") ?: return
        if (frames.length() == 0) return
        val frameLimit = targetFrame.coerceIn(1, frames.length())
        val display = sortedMapOf<Int, DisplayEntry>()

        for (frameIndex in 0 until frameLimit) {
            val events = frames.optJSONObject(frameIndex)?.optJSONArray("events") ?: continue
            for (eventIndex in 0 until events.length()) {
                val event = events.optJSONObject(eventIndex) ?: continue
                val depth = event.optInt("depth", -1)
                if (depth < 0) continue
                when (event.optString("type")) {
                    "remove" -> display.remove(depth)
                    "place" -> {
                        val previous = display[depth]
                        val isMove = (event.optInt("flags", 0) and 0x01) != 0
                        val retained = if (isMove) previous else null
                        val characterId = if (event.has("character_id") && !event.isNull("character_id")) {
                            event.optInt("character_id", -1).takeIf { it >= 0 }
                        } else retained?.characterId
                        val local = if (event.has("matrix")) {
                            parseMatrix(event.optJSONObject("matrix"))
                        } else retained?.transform ?: TimelineAffine()
                        val color = if (event.has("color_transform")) {
                            parseColorTransform(event.optJSONObject("color_transform"))
                        } else retained?.colorTransform ?: TimelineColorTransform.IDENTITY
                        val visible = if (event.has("visible")) {
                            event.optBoolean("visible", true)
                        } else retained?.visible ?: true
                        val startFrame = retained?.startFrame ?: (frameIndex + 1)
                        display[depth] = DisplayEntry(characterId, local, color, visible, startFrame)
                    }
                }
            }
        }

        for (entry in display.values) {
            if (!entry.visible) continue
            val id = entry.characterId ?: continue
            val combined = parent.then(entry.transform)
            val combinedColor = parentColor.then(entry.colorTransform)
            val child = sprites[id]
            if (child != null) {
                val count = child.optInt("frame_count", 0)
                if (count > 0) {
                    // A nested sprite starts its own playback clock when it is placed.
                    // Move-only updates retain that start frame; replacement placements reset it.
                    val childStartFrame = timelineStartFrame + entry.startFrame - 1L
                    val childElapsedFrame = max(0L, absoluteFrame - childStartFrame) + 1L
                    val childFrame = ((childElapsedFrame - 1L) % count).toInt() + 1
                    collect(
                        child, childFrame, combined, output, recursionDepth + 1,
                        combinedColor, absoluteFrame, childStartFrame
                    )
                }
            } else {
                output.add(TimelineBitmapInstance(id, combined, combinedColor))
            }
        }
    }

    private fun parseMatrix(matrix: JSONObject?): TimelineAffine {
        if (matrix == null) return TimelineAffine()
        return TimelineAffine(
            a = matrix.optDouble("scale_x", 1.0),
            b = matrix.optDouble("rotate_skew_1", 0.0),
            c = matrix.optDouble("rotate_skew_0", 0.0),
            d = matrix.optDouble("scale_y", 1.0),
            tx = matrix.optDouble("translate_x_twips", 0.0),
            ty = matrix.optDouble("translate_y_twips", 0.0)
        )
    }

    private fun parseColorTransform(value: JSONObject?): TimelineColorTransform {
        if (value == null) return TimelineColorTransform.IDENTITY
        val mult = value.optJSONArray("multiply")
        val add = value.optJSONArray("add")
        return TimelineColorTransform(
            FloatArray(4) { index ->
                (mult?.optDouble(index, 256.0) ?: 256.0).toFloat() / 256f
            },
            FloatArray(4) { index ->
                (add?.optDouble(index, 0.0) ?: 0.0).toFloat() / 255f
            }
        )
    }

    companion object {
        private const val MAX_RECURSION = 32
        private const val MAX_TIMELINE_BYTES = 32 * 1024 * 1024

        fun load(
            assets: android.content.res.AssetManager,
            manifestAssetPath: String = "socialwars/timelines/avenger_mech.json"
        ): NativeTimelinePlayer? {
            val bytes = try {
                assets.open(manifestAssetPath).use { input ->
                    val data = input.readBytes()
                    if (data.isEmpty() || data.size > MAX_TIMELINE_BYTES) return null
                    data
                }
            } catch (_: Exception) {
                return null
            }
            if (NativeBridge.validateTimelineManifest(bytes) != 0) return null
            return try {
                val manifest = JSONObject(String(bytes, Charsets.UTF_8))
                val sourceSha256 = manifest.getString("source_sha256")
                val root = manifest.getJSONObject("root_timeline")
                val spriteArray = manifest.getJSONArray("sprites")
                val sprites = HashMap<Int, JSONObject>(spriteArray.length())
                for (index in 0 until spriteArray.length()) {
                    val sprite = spriteArray.getJSONObject(index)
                    val id = sprite.getInt("sprite_id")
                    if (sprites.put(id, sprite) != null) return null
                }
                val rate = manifest.optDouble("frame_rate", 24.0).coerceIn(1.0, 120.0)
                NativeTimelinePlayer(root, sprites, rate, sourceSha256)
            } catch (_: Exception) {
                null
            }
        }
    }
}
