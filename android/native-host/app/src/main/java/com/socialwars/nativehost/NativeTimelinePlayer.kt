package com.socialwars.nativehost

import org.json.JSONObject
import kotlin.math.max
import kotlin.math.min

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
    val colorTransform: TimelineColorTransform = TimelineColorTransform.IDENTITY,
    val blendMode: Int = 0,
    val ratio: Int = 0,
    val clipRectTwips: FloatArray? = null
)

/**
 * Plays the imported, non-ActionScript SWF display list.
 * Supports frame-label animation segments (idle/move/attack/construct), PlaceObject3 blend/filter
 * metadata, morph ratios, and clip-depth mask bounds.
 */
internal class NativeTimelinePlayer private constructor(
    private val root: JSONObject,
    private val sprites: Map<Int, JSONObject>,
    private val frameRate: Double,
    val sourceSha256: String
) {
    private val rootFrameCount = root.optInt("frame_count", 0)
    private val rootSegments = extractLabelSegments(root)
    private val spriteSegments = sprites.mapValues { (_, sprite) -> extractLabelSegments(sprite) }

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
    private var cachedAnimationState = ""
    private var cachedInstances: List<TimelineBitmapInstance> = emptyList()

    fun frameAt(elapsedNanos: Long, animationState: String = "idle"): List<TimelineBitmapInstance> {
        if (rootFrameCount <= 0) return emptyList()
        val canonicalState = canonicalAnimationState(animationState)
        val seconds = max(0L, elapsedNanos) / 1_000_000_000.0
        val elapsedFrame = (seconds * frameRate).toLong() + 1L
        if (elapsedFrame == cachedElapsedFrame && canonicalState == cachedAnimationState) {
            return cachedInstances
        }
        val rootRange = resolveSegmentRange(rootSegments, canonicalState, rootFrameCount)
        val rangeLen = (rootRange.last - rootRange.first + 1).coerceAtLeast(1)
        val rootFrame = rootRange.first + ((elapsedFrame - 1L) % rangeLen).toInt()

        val output = ArrayList<TimelineBitmapInstance>()
        collect(
            root, rootFrame, TimelineAffine(), output, 0,
            absoluteFrame = elapsedFrame,
            timelineStartFrame = 1L,
            animationState = canonicalState,
            segments = rootSegments,
            activeClipRect = null
        )
        cachedElapsedFrame = elapsedFrame
        cachedAnimationState = canonicalState
        cachedInstances = output
        return cachedInstances
    }

    private data class DisplayEntry(
        val characterId: Int?,
        val transform: TimelineAffine,
        val colorTransform: TimelineColorTransform,
        val visible: Boolean,
        val startFrame: Int,
        val blendMode: Int = 0,
        val ratio: Int = 0,
        val clipDepth: Int = 0
    )

    private fun collect(
        timeline: JSONObject,
        targetFrame: Int,
        parent: TimelineAffine,
        output: MutableList<TimelineBitmapInstance>,
        recursionDepth: Int,
        parentColor: TimelineColorTransform = TimelineColorTransform.IDENTITY,
        absoluteFrame: Long,
        timelineStartFrame: Long,
        animationState: String,
        segments: Map<String, IntRange>,
        activeClipRect: FloatArray?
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
                        var color = if (event.has("color_transform")) {
                            parseColorTransform(event.optJSONObject("color_transform"))
                        } else retained?.colorTransform ?: TimelineColorTransform.IDENTITY
                        if (event.has("filters")) {
                            parseFilterColorTransform(event.optJSONArray("filters"))?.let { filterCx ->
                                color = color.then(filterCx)
                            }
                        }
                        val visible = if (event.has("visible")) {
                            event.optBoolean("visible", true)
                        } else retained?.visible ?: true
                        val blendMode = if (event.has("blend_mode")) {
                            event.optInt("blend_mode", 0)
                        } else retained?.blendMode ?: 0
                        val ratio = if (event.has("ratio")) {
                            event.optInt("ratio", 0)
                        } else retained?.ratio ?: 0
                        val clipDepth = if (event.has("clip_depth")) {
                            event.optInt("clip_depth", 0)
                        } else retained?.clipDepth ?: 0
                        val startFrame = retained?.startFrame ?: (frameIndex + 1)
                        display[depth] = DisplayEntry(
                            characterId, local, color, visible, startFrame,
                            blendMode = blendMode, ratio = ratio, clipDepth = clipDepth
                        )
                    }
                }
            }
        }

        var clipUntilDepth = 0
        var localClipRect: FloatArray? = activeClipRect

        for ((depth, entry) in display) {
            if (depth > clipUntilDepth) {
                clipUntilDepth = 0
                localClipRect = activeClipRect
            }
            if (!entry.visible) continue
            val id = entry.characterId ?: continue
            val combined = parent.then(entry.transform)
            if (entry.clipDepth > 0 && entry.clipDepth >= depth) {
                clipUntilDepth = entry.clipDepth
                val clipBox = estimateClipRectTwips(combined)
                localClipRect = intersectClipRects(activeClipRect, clipBox)
                continue
            }
            val combinedColor = parentColor.then(entry.colorTransform)
            val child = sprites[id]
            if (child != null) {
                val count = child.optInt("frame_count", 0)
                if (count > 0) {
                    val childSegments = spriteSegments[id] ?: emptyMap()
                    val childRange = resolveSegmentRange(childSegments, animationState, count)
                    val childLen = (childRange.last - childRange.first + 1).coerceAtLeast(1)
                    val childStartFrame = timelineStartFrame + entry.startFrame - 1L
                    val childElapsedFrame = max(0L, absoluteFrame - childStartFrame) + 1L
                    val childFrame = childRange.first + ((childElapsedFrame - 1L) % childLen).toInt()
                    collect(
                        child, childFrame, combined, output, recursionDepth + 1,
                        combinedColor, absoluteFrame, childStartFrame,
                        animationState, childSegments, localClipRect
                    )
                }
            } else {
                output.add(
                    TimelineBitmapInstance(
                        characterId = id,
                        transform = combined,
                        colorTransform = combinedColor,
                        blendMode = entry.blendMode,
                        ratio = entry.ratio,
                        clipRectTwips = localClipRect
                    )
                )
            }
        }
    }

    private fun estimateClipRectTwips(affine: TimelineAffine): FloatArray {
        val halfExtent = 2048.0
        val p0 = affine.point(-halfExtent, -halfExtent)
        val p1 = affine.point(halfExtent, -halfExtent)
        val p2 = affine.point(halfExtent, halfExtent)
        val p3 = affine.point(-halfExtent, halfExtent)
        val minX = minOf(p0.first, p1.first, p2.first, p3.first).toFloat()
        val minY = minOf(p0.second, p1.second, p2.second, p3.second).toFloat()
        val maxX = maxOf(p0.first, p1.first, p2.first, p3.first).toFloat()
        val maxY = maxOf(p0.second, p1.second, p2.second, p3.second).toFloat()
        return floatArrayOf(minX, minY, maxX, maxY)
    }

    private fun intersectClipRects(outer: FloatArray?, inner: FloatArray): FloatArray {
        if (outer == null) return inner
        return floatArrayOf(
            max(outer[0], inner[0]),
            max(outer[1], inner[1]),
            min(outer[2], inner[2]),
            min(outer[3], inner[3])
        )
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

    private fun parseFilterColorTransform(filters: org.json.JSONArray?): TimelineColorTransform? {
        if (filters == null || filters.length() == 0) return null
        var result: TimelineColorTransform? = null
        for (i in 0 until filters.length()) {
            val f = filters.optJSONObject(i) ?: continue
            when (f.optString("type")) {
                "color_matrix" -> {
                    val m = f.optJSONArray("matrix") ?: continue
                    if (m.length() >= 20) {
                        val mult = floatArrayOf(
                            m.optDouble(0, 1.0).toFloat().coerceIn(0f, 4f),
                            m.optDouble(6, 1.0).toFloat().coerceIn(0f, 4f),
                            m.optDouble(12, 1.0).toFloat().coerceIn(0f, 4f),
                            m.optDouble(18, 1.0).toFloat().coerceIn(0f, 4f)
                        )
                        val add = floatArrayOf(
                            (m.optDouble(4, 0.0) / 255.0).toFloat().coerceIn(-1f, 1f),
                            (m.optDouble(9, 0.0) / 255.0).toFloat().coerceIn(-1f, 1f),
                            (m.optDouble(14, 0.0) / 255.0).toFloat().coerceIn(-1f, 1f),
                            (m.optDouble(19, 0.0) / 255.0).toFloat().coerceIn(-1f, 1f)
                        )
                        val cx = TimelineColorTransform(mult, add)
                        result = result?.then(cx) ?: cx
                    }
                }
                "glow" -> {
                    val c = f.optJSONArray("color") ?: continue
                    if (c.length() >= 4) {
                        val strength = 0.14f
                        val cx = TimelineColorTransform(
                            floatArrayOf(1f, 1f, 1f, 1f),
                            floatArrayOf(
                                (c.optDouble(0, 0.0) / 255.0).toFloat() * strength,
                                (c.optDouble(1, 0.0) / 255.0).toFloat() * strength,
                                (c.optDouble(2, 0.0) / 255.0).toFloat() * strength,
                                0f
                            )
                        )
                        result = result?.then(cx) ?: cx
                    }
                }
            }
        }
        return result
    }

    private fun extractLabelSegments(timeline: JSONObject): Map<String, IntRange> {
        val frames = timeline.optJSONArray("frames") ?: return emptyMap()
        val count = frames.length()
        if (count == 0) return emptyMap()
        val labels = ArrayList<Pair<String, Int>>()
        for (i in 0 until count) {
            val rawLabel = frames.optJSONObject(i)?.optString("label", "")?.trim().orEmpty()
            if (rawLabel.isNotEmpty()) {
                labels.add(canonicalAnimationState(rawLabel) to (i + 1))
            }
        }
        if (labels.isEmpty()) return emptyMap()
        val segments = LinkedHashMap<String, IntRange>()
        for (idx in labels.indices) {
            val (state, start) = labels[idx]
            val end = if (idx + 1 < labels.size) {
                (labels[idx + 1].second - 1).coerceAtLeast(start)
            } else {
                count
            }
            segments.putIfAbsent(state, start..end)
        }
        return segments
    }

    private fun resolveSegmentRange(
        segments: Map<String, IntRange>,
        animationState: String,
        totalFrames: Int
    ): IntRange {
        if (totalFrames <= 0) return 1..1
        return segments[animationState] ?: (1..totalFrames)
    }

    private fun canonicalAnimationState(raw: String): String {
        val lower = raw.trim().lowercase()
        return when {
            lower in setOf("idle", "stand", "wait", "stop", "ready", "still") -> "idle"
            lower in setOf("move", "walk", "run", "fly", "march", "moving") -> "move"
            lower in setOf("attack", "fire", "shoot", "shot", "hit", "fight", "atk") -> "attack"
            lower in setOf("construct", "build", "building", "work", "repair") -> "construct"
            lower in setOf("die", "death", "dead", "destroy") -> "die"
            else -> lower
        }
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
