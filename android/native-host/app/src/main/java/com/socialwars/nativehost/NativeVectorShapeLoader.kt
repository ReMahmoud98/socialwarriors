package com.socialwars.nativehost

import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.Shader
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.ceil
import kotlin.math.max

internal data class PendingVectorShape(
    val characterId: Int,
    val bitmap: Bitmap,
    val xminTwips: Int,
    val yminTwips: Int,
    val xmaxTwips: Int,
    val ymaxTwips: Int,
    val endBitmap: Bitmap? = null,
    val endXminTwips: Int = xminTwips,
    val endYminTwips: Int = yminTwips,
    val endXmaxTwips: Int = xmaxTwips,
    val endYmaxTwips: Int = ymaxTwips
)

/**
 * Converts supported SWF vector fills/curves to bounded ARGB textures on the GL thread's
 * caller. SWF coordinates remain twips until rasterization, and source hashes are checked
 * before a shape manifest is accepted.
 */
internal object NativeVectorShapeLoader {
    private const val MAX_MANIFEST_BYTES = 24 * 1024 * 1024
    private const val MAX_SHAPES = 512
    private const val MAX_SHAPE_DIMENSION = 2048
    private const val MAX_BITMAP_FILL_PIXELS = 1_500_000L
    private const val TWIPS_PER_PIXEL = 20.0

    private class BitmapFillCache(
        private val pages: List<Bitmap>,
        private val regions: Map<Int, AtlasSpriteRegion>
    ) {
        private val bitmaps = HashMap<Int, Bitmap>()
        private var totalPixels = 0L

        fun get(characterId: Int): Bitmap? {
            bitmaps[characterId]?.let { return it }
            val region = regions[characterId] ?: return null
            val page = pages.getOrNull(region.pageIndex) ?: return null
            if (page.isRecycled || region.width <= 0 || region.height <= 0 ||
                region.x < 0 || region.y < 0 ||
                region.x + region.width > page.width ||
                region.y + region.height > page.height
            ) return null
            val pixels = region.width.toLong() * region.height.toLong()
            if (pixels > MAX_BITMAP_FILL_PIXELS - totalPixels) return null
            val bitmap = Bitmap.createBitmap(
                page, region.x, region.y, region.width, region.height
            )
            bitmaps[characterId] = bitmap
            totalPixels += pixels
            return bitmap
        }

        fun recycle() {
            bitmaps.values.forEach { if (!it.isRecycled) it.recycle() }
            bitmaps.clear()
            totalPixels = 0L
        }
    }

    fun load(
        assets: AssetManager,
        manifestAssetPath: String,
        expectedSourceSha256: String,
        maxTotalPixels: Long,
        maxShapeCount: Int = MAX_SHAPES,
        bitmapAtlasPages: List<Bitmap> = emptyList(),
        bitmapAtlasRegions: Map<Int, AtlasSpriteRegion> = emptyMap()
    ): List<PendingVectorShape> {
        if (maxTotalPixels <= 0L || maxShapeCount <= 0) return emptyList()
        val bytes = try {
            assets.open(manifestAssetPath).use { stream ->
                val data = stream.readBytes()
                if (data.isEmpty() || data.size > MAX_MANIFEST_BYTES) return emptyList()
                data
            }
        } catch (_: Exception) {
            return emptyList()
        }

        val root = try {
            JSONObject(String(bytes, Charsets.UTF_8))
        } catch (_: Exception) {
            return emptyList()
        }
        if (root.optInt("schema_version", -1) != 1 ||
            root.optString("source_sha256") != expectedSourceSha256
        ) return emptyList()

        val records = root.optJSONArray("shapes") ?: return emptyList()
        val result = ArrayList<PendingVectorShape>()
        val ids = HashSet<Int>()
        var totalPixels = 0L
        val bitmapFillCache = BitmapFillCache(bitmapAtlasPages, bitmapAtlasRegions)

        try {
        for (index in 0 until minOf(records.length(), MAX_SHAPES, maxShapeCount)) {
            val record = records.optJSONObject(index) ?: continue
            val characterId = record.optInt("character_id", -1)
            if (characterId < 0 || !ids.add(characterId)) continue

            val bounds = record.optJSONObject("bounds_twips") ?: continue
            val xmin = bounds.optInt("xmin", 0)
            val ymin = bounds.optInt("ymin", 0)
            val xmax = bounds.optInt("xmax", 0)
            val ymax = bounds.optInt("ymax", 0)
            val width = ceil((xmax - xmin).coerceAtLeast(1) / TWIPS_PER_PIXEL).toInt()
            val height = ceil((ymax - ymin).coerceAtLeast(1) / TWIPS_PER_PIXEL).toInt()
            if (width !in 1..MAX_SHAPE_DIMENSION || height !in 1..MAX_SHAPE_DIMENSION) continue
            val pixels = width.toLong() * height.toLong()
            if (pixels > maxTotalPixels - totalPixels) continue

            val bitmap = try {
                rasterize(record, width, height, xmin, ymin, bitmapFillCache, fillsKey = "fills", linesKey = "lines")
            } catch (_: Exception) {
                null
            } ?: continue

            totalPixels += pixels

            var endBitmap: Bitmap? = null
            var endXmin = xmin
            var endYmin = ymin
            var endXmax = xmax
            var endYmax = ymax
            if (record.optBoolean("is_morph", false)) {
                val endBounds = record.optJSONObject("end_bounds_twips")
                if (endBounds != null) {
                    endXmin = endBounds.optInt("xmin", xmin)
                    endYmin = endBounds.optInt("ymin", ymin)
                    endXmax = endBounds.optInt("xmax", xmax)
                    endYmax = endBounds.optInt("ymax", ymax)
                    val endW = ceil((endXmax - endXmin).coerceAtLeast(1) / TWIPS_PER_PIXEL).toInt()
                    val endH = ceil((endYmax - endYmin).coerceAtLeast(1) / TWIPS_PER_PIXEL).toInt()
                    val endPixels = endW.toLong() * endH.toLong()
                    if (endW in 1..MAX_SHAPE_DIMENSION && endH in 1..MAX_SHAPE_DIMENSION &&
                        endPixels <= maxTotalPixels - totalPixels
                    ) {
                        endBitmap = try {
                            rasterize(
                                record, endW, endH, endXmin, endYmin, bitmapFillCache,
                                fillsKey = "end_fills", linesKey = "end_lines"
                            )
                        } catch (_: Exception) {
                            null
                        }
                        if (endBitmap != null) {
                            totalPixels += endPixels
                        }
                    }
                }
            }

            result.add(
                PendingVectorShape(
                    characterId, bitmap, xmin, ymin, xmax, ymax,
                    endBitmap, endXmin, endYmin, endXmax, endYmax
                )
            )
            if (totalPixels >= maxTotalPixels) break
        }
        return result
        } finally {
            bitmapFillCache.recycle()
        }
    }

    private fun rasterize(
        record: JSONObject,
        width: Int,
        height: Int,
        xmin: Int,
        ymin: Int,
        bitmapFillCache: BitmapFillCache,
        fillsKey: String = "fills",
        linesKey: String = "lines"
    ): Bitmap? {
        val fills = record.optJSONArray(fillsKey) ?: JSONArray()
        val lines = record.optJSONArray(linesKey) ?: JSONArray()
        if (fills.length() == 0 && lines.length() == 0) return null

        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            val scale = (1.0 / TWIPS_PER_PIXEL).toFloat()
            canvas.scale(scale, scale)
            canvas.translate(-xmin.toFloat(), -ymin.toFloat())

            val shapeFlags = record.optInt("shape4_flags", 0)
            val fillType = if ((shapeFlags and 0x04) != 0) {
                Path.FillType.WINDING
            } else {
                Path.FillType.EVEN_ODD
            }

            for (index in 0 until fills.length()) {
                val fill = fills.optJSONObject(index) ?: continue
                val paintJson = fill.optJSONObject("paint") ?: continue
                val paint = makeFillPaint(paintJson, xmin, ymin, bitmapFillCache) ?: continue
                val path = makePath(fill.optJSONArray("contours"), fillType) ?: continue
                canvas.drawPath(path, paint)
            }

            for (index in 0 until lines.length()) {
                val line = lines.optJSONObject(index) ?: continue
                val style = line.optJSONObject("paint") ?: continue
                val path = makePath(line.optJSONArray("contours"), Path.FillType.WINDING) ?: continue
                val paint = when {
                    style.optJSONObject("fill") != null ->
                        makeFillPaint(style.getJSONObject("fill"), xmin, ymin, bitmapFillCache)
                    style.optJSONObject("color") != null ->
                        Paint(Paint.ANTI_ALIAS_FLAG).apply {
                            color = colorFromJson(style.getJSONObject("color"))
                        }
                    else -> null
                } ?: continue
                paint.style = Paint.Style.STROKE
                paint.strokeWidth = style.optInt("width_twips", 20).coerceAtLeast(1).toFloat()
                paint.strokeCap = when (style.optInt("end_cap", 0)) {
                    1 -> Paint.Cap.ROUND
                    2 -> Paint.Cap.SQUARE
                    else -> Paint.Cap.BUTT
                }
                paint.strokeJoin = when (style.optInt("join", 0)) {
                    1 -> Paint.Join.ROUND
                    2 -> Paint.Join.BEVEL
                    else -> Paint.Join.MITER
                }
                canvas.drawPath(path, paint)
            }
            return bitmap
        } catch (error: Exception) {
            bitmap.recycle()
            throw error
        }
    }

    private fun makePath(contours: JSONArray?, fillType: Path.FillType): Path? {
        if (contours == null || contours.length() == 0) return null
        val path = Path().apply { this.fillType = fillType }
        var commandsAdded = 0

        for (contourIndex in 0 until contours.length()) {
            val commands = contours.optJSONArray(contourIndex) ?: continue
            for (commandIndex in 0 until commands.length()) {
                val command = commands.optJSONArray(commandIndex) ?: continue
                when (command.optString(0)) {
                    "M" -> {
                        path.moveTo(command.optDouble(1).toFloat(), command.optDouble(2).toFloat())
                        commandsAdded++
                    }
                    "L" -> {
                        path.lineTo(command.optDouble(1).toFloat(), command.optDouble(2).toFloat())
                        commandsAdded++
                    }
                    "Q" -> {
                        path.quadTo(
                            command.optDouble(1).toFloat(),
                            command.optDouble(2).toFloat(),
                            command.optDouble(3).toFloat(),
                            command.optDouble(4).toFloat()
                        )
                        commandsAdded++
                    }
                    "Z" -> {
                        path.close()
                        commandsAdded++
                    }
                }
            }
        }
        return path.takeIf { commandsAdded > 0 }
    }

    private fun makeFillPaint(
        fill: JSONObject,
        xmin: Int,
        ymin: Int,
        bitmapFillCache: BitmapFillCache
    ): Paint? {
        val type = fill.optString("type")
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        when (type) {
            "solid" -> {
                val color = fill.optJSONObject("color") ?: return null
                paint.color = colorFromJson(color)
            }
            "linear-gradient", "radial-gradient", "focal-gradient" -> {
                val stops = fill.optJSONArray("stops") ?: return null
                if (stops.length() == 0) return null
                val colors = IntArray(stops.length())
                val positions = FloatArray(stops.length())
                for (index in 0 until stops.length()) {
                    val stop = stops.optJSONObject(index) ?: return null
                    val color = stop.optJSONObject("color") ?: return null
                    colors[index] = colorFromJson(color)
                    positions[index] = stop.optInt("ratio", 0).coerceIn(0, 255) / 255f
                }
                if (colors.size == 1) {
                    val only = colors[0]
                    paint.color = only
                } else {
                    val tileMode = when (fill.optInt("spread_mode", 0)) {
                        1 -> Shader.TileMode.REPEAT
                        2 -> Shader.TileMode.MIRROR
                        else -> Shader.TileMode.CLAMP
                    }
                    val shader = if (type == "linear-gradient") {
                        LinearGradient(
                            -16384f, 0f, 16384f, 0f, colors, positions, tileMode
                        )
                    } else {
                        RadialGradient(
                            0f, 0f, 16384f, colors, positions, tileMode
                        )
                    }
                    fill.optJSONObject("matrix")?.let { matrixJson ->
                        val matrix = swfMatrix(matrixJson)
                        shader.setLocalMatrix(matrix)
                    }
                    paint.shader = shader
                }
            }
            "bitmap-fill" -> {
                val bitmapId = fill.optInt("bitmap_id", -1)
                val bitmap = bitmapFillCache.get(bitmapId) ?: return null
                val mode = fill.optInt("mode", 0x40)
                val tileMode = when (mode) {
                    0x41, 0x43 -> Shader.TileMode.CLAMP
                    else -> Shader.TileMode.REPEAT
                }
                val shader = BitmapShader(bitmap, tileMode, tileMode)
                fill.optJSONObject("matrix")?.let { matrixJson ->
                    shader.setLocalMatrix(swfMatrix(matrixJson))
                }
                paint.isFilterBitmap = mode == 0x40 || mode == 0x41
                paint.shader = shader
            }
            else -> return null
        }
        paint.style = Paint.Style.FILL
        return paint
    }

    private fun swfMatrix(matrixJson: JSONObject): Matrix {
        val sx = matrixJson.optDouble("scale_x", 1.0).toFloat()
        val sy = matrixJson.optDouble("scale_y", 1.0).toFloat()
        val r0 = matrixJson.optDouble("rotate_skew_0", 0.0).toFloat()
        val r1 = matrixJson.optDouble("rotate_skew_1", 0.0).toFloat()
        val tx = matrixJson.optInt("translate_x_twips", 0).toFloat()
        val ty = matrixJson.optInt("translate_y_twips", 0).toFloat()
        val matrix = Matrix()
        matrix.setValues(
            floatArrayOf(
                sx, r0, tx,
                r1, sy, ty,
                0f, 0f, 1f
            )
        )
        return matrix
    }

    private fun colorFromJson(color: JSONObject): Int = Color.argb(
        color.optInt("a", 255).coerceIn(0, 255),
        color.optInt("r", 0).coerceIn(0, 255),
        color.optInt("g", 0).coerceIn(0, 255),
        color.optInt("b", 0).coerceIn(0, 255)
    )
}
