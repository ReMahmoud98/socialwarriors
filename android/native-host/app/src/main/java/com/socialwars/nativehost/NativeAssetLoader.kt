package com.socialwars.nativehost

import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import org.json.JSONObject

internal data class AtlasSpriteRegion(
    val characterId: Int,
    val pageIndex: Int,
    val x: Int,
    val y: Int,
    val width: Int,
    val height: Int,
    val pageWidth: Int,
    val pageHeight: Int
)

internal data class LoadedTextureAtlas(
    val pages: List<Bitmap>,
    val regions: Map<Int, AtlasSpriteRegion>,
    val sourceSha256: String
)

/**
 * Loads SWF-extracted bitmap files from app assets and builds bounded GPU-ready atlas pages.
 *
 * Expected asset layout:
 *   assets/socialwars/bitmaps/manifest.json
 *   assets/socialwars/bitmaps/<manifest path>
 *
 * JPEG3/JPEG4 grayscale alpha PNGs are expanded into the JPEG's alpha channel before packing.
 */
internal object NativeAssetLoader {
    private const val MAX_MANIFEST_BYTES = 32 * 1024 * 1024
    private const val MAX_ATLAS_DIMENSION = 2048
    private const val MAX_ATLAS_PIXELS = 16_000_000L
    private const val MAX_TOTAL_ATLAS_PIXELS = 12_000_000L

    fun load(
        assets: AssetManager,
        manifestAssetPath: String = "socialwars/bitmaps/manifest.json",
        maxTotalAtlasPixels: Long = MAX_TOTAL_ATLAS_PIXELS
    ): LoadedTextureAtlas? {
        if (maxTotalAtlasPixels <= 0L) return null
        val manifestBytes = try {
            assets.open(manifestAssetPath).use { input ->
                val bytes = input.readBytes()
                if (bytes.isEmpty() || bytes.size > MAX_MANIFEST_BYTES) return null
                bytes
            }
        } catch (_: Exception) {
            return null
        }

        if (NativeBridge.validateBitmapManifest(manifestBytes) != 0) return null
        val layoutBytes = NativeBridge.buildAtlasLayout(manifestBytes, MAX_ATLAS_DIMENSION, 2) ?: return null

        val pages = ArrayList<Bitmap>()
        var completed = false
        return try {
            val manifest = JSONObject(String(manifestBytes, Charsets.UTF_8))
            val sourceSha256 = manifest.getString("source_sha256")
            val records = manifest.getJSONArray("bitmaps")
            val byId = HashMap<Int, JSONObject>(records.length())
            for (i in 0 until records.length()) {
                val record = records.getJSONObject(i)
                byId[record.getInt("character_id")] = record
            }

            val layout = JSONObject(String(layoutBytes, Charsets.UTF_8))
            val pageJson = layout.getJSONArray("pages")
            val regions = HashMap<Int, AtlasSpriteRegion>()
            var totalAtlasPixels = 0L

            for (pageIndex in 0 until pageJson.length()) {
                val page = pageJson.getJSONObject(pageIndex)
                val width = page.getInt("width")
                val height = page.getInt("height")
                if (width <= 0 || height <= 0 ||
                    width > MAX_ATLAS_DIMENSION || height > MAX_ATLAS_DIMENSION ||
                    width.toLong() * height.toLong() > MAX_ATLAS_PIXELS
                ) return null

                val pagePixels = width.toLong() * height.toLong()
                if (totalAtlasPixels + pagePixels > minOf(MAX_TOTAL_ATLAS_PIXELS, maxTotalAtlasPixels)) return null
                totalAtlasPixels += pagePixels
                val atlasBitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
                pages.add(atlasBitmap)
                val canvas = Canvas(atlasBitmap)
                val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.DITHER_FLAG)
                val entries = page.getJSONArray("regions")

                for (regionIndex in 0 until entries.length()) {
                    val region = entries.getJSONObject(regionIndex)
                    val id = region.getInt("character_id")
                    val record = byId[id] ?: return null
                    val relativePath = record.getString("path")
                    val sourcePath = resolveAssetPath(manifestAssetPath, relativePath) ?: return null
                    var decoded = assets.open(sourcePath).use { BitmapFactory.decodeStream(it) } ?: return null

                    if (decoded.width != record.getInt("width") ||
                        decoded.height != record.getInt("height")
                    ) {
                        decoded.recycle()
                        return null
                    }

                    if (record.optBoolean("alpha", false) && record.has("alpha_payload")) {
                        val alphaPath = resolveAssetPath(
                            manifestAssetPath, record.getString("alpha_payload")
                        ) ?: run {
                            decoded.recycle()
                            return null
                        }
                        val alphaBitmap = assets.open(alphaPath).use {
                            BitmapFactory.decodeStream(it)
                        } ?: run {
                            decoded.recycle()
                            return null
                        }
                        if (alphaBitmap.width != decoded.width || alphaBitmap.height != decoded.height) {
                            alphaBitmap.recycle()
                            decoded.recycle()
                            return null
                        }
                        decoded = applyGrayscaleAlpha(decoded, alphaBitmap)
                        alphaBitmap.recycle()
                    }

                    val x = region.getInt("x")
                    val y = region.getInt("y")
                    val regionWidth = region.getInt("width")
                    val regionHeight = region.getInt("height")
                    if (x < 0 || y < 0 || regionWidth != decoded.width ||
                        regionHeight != decoded.height || x + regionWidth > width ||
                        y + regionHeight > height
                    ) {
                        decoded.recycle()
                        return null
                    }
                    canvas.drawBitmap(decoded, x.toFloat(), y.toFloat(), paint)
                    decoded.recycle()
                    regions[id] = AtlasSpriteRegion(id, pageIndex, x, y, regionWidth, regionHeight, width, height)
                }
            }
            completed = true
            LoadedTextureAtlas(pages, regions, sourceSha256)
        } catch (_: Exception) {
            null
        } finally {
            // Early validation exits must not retain partially allocated native bitmaps.
            if (!completed) pages.forEach { bitmap ->
                if (!bitmap.isRecycled) bitmap.recycle()
            }
        }
    }

    private fun resolveAssetPath(manifestPath: String, relative: String): String? {
        if (relative.isBlank() || relative.startsWith("/") || relative.contains('\\') ||
            relative.split('/').any { it.isBlank() || it == "." || it == ".." }
        ) return null
        val parent = manifestPath.substringBeforeLast('/', "")
        return if (parent.isEmpty()) relative else "$parent/$relative"
    }

    private fun applyGrayscaleAlpha(color: Bitmap, grayscale: Bitmap): Bitmap {
        val width = color.width
        val height = color.height
        val count = width.toLong() * height.toLong()
        require(count <= MAX_ATLAS_PIXELS)
        // Process one scanline at a time: two full-image IntArrays can exceed the
        // available heap on the project's 32-bit ARMv7 target.
        val colors = IntArray(width)
        val alphaPixels = IntArray(width)
        val merged = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        try {
            for (y in 0 until height) {
                color.getPixels(colors, 0, width, 0, y, width, 1)
                grayscale.getPixels(alphaPixels, 0, width, 0, y, width, 1)
                for (x in 0 until width) {
                    val gray = (alphaPixels[x] shr 16) and 0xff
                    colors[x] = (colors[x] and 0x00ffffff) or (gray shl 24)
                }
                merged.setPixels(colors, 0, width, 0, y, width, 1)
            }
        } catch (error: Exception) {
            merged.recycle()
            throw error
        } finally {
            color.recycle()
        }
        return merged
    }
}
