package com.socialwars.nativehost

import android.content.res.AssetManager
import org.json.JSONObject

internal data class NativeSpriteSource(
    val spriteKey: String,
    val source: String,
    val sourceSha256: String,
    val bitmapManifestPath: String,
    val timelineManifestPath: String,
    val shapeManifestPath: String,
    val bitmapCount: Int,
    val spriteCount: Int,
    val shapeCount: Int,
    val unsupportedShapeCount: Int
)

/**
 * Small runtime index for independently extracted SWF files.
 *
 * Character IDs are local to their source SWF, so every sprite source keeps its
 * bitmap and timeline manifests together. The catalog stores paths only; image
 * pages are loaded lazily by the renderer to keep memory use bounded.
 */
internal class NativeSpriteCatalog private constructor(
    val sources: Map<String, NativeSpriteSource>
) {
    fun get(spriteKey: String): NativeSpriteSource? = sources[spriteKey]

    companion object {
        private const val MAX_CATALOG_BYTES = 2 * 1024 * 1024
        private const val MAX_SOURCES = 300
        private const val CATALOG_PATH = "socialwars/sprite_catalog/catalog.json"

        fun load(
            assets: AssetManager,
            catalogAssetPath: String = CATALOG_PATH,
            expectedSpritePrefix: String = "sprites"
        ): NativeSpriteCatalog? {
            if (!isSafeRelativePath(expectedSpritePrefix)) return null
            val bytes = try {
                assets.open(catalogAssetPath).use { input ->
                    val data = input.readBytes()
                    if (data.isEmpty() || data.size > MAX_CATALOG_BYTES) return null
                    data
                }
            } catch (_: Exception) {
                return null
            }

            return try {
                val root = JSONObject(String(bytes, Charsets.UTF_8))
                if (root.optInt("schema_version", -1) != 1) return null
                val records = root.getJSONArray("sources")
                if (records.length() > MAX_SOURCES) return null
                val parent = catalogAssetPath.substringBeforeLast('/')
                val indexed = LinkedHashMap<String, NativeSpriteSource>()

                for (index in 0 until records.length()) {
                    val record = records.getJSONObject(index)
                    if (record.optString("status") != "extracted") continue

                    val source = record.getString("source")
                    val spriteKey = record.getString("sprite_key")
                    val hash = record.getString("source_sha256")
                    if (!isSafeRelativePath(source) ||
                        !spriteKey.startsWith("$expectedSpritePrefix/") ||
                        !isSafeRelativePath(spriteKey) ||
                        !isSha256(hash)
                    ) return null

                    val bitmapRelative = record.getString("bitmap_manifest")
                    val timelineRelative = record.getString("timeline_manifest")
                    val shapeRelative = record.getString("shape_manifest")
                    if (!isSafeRelativePath(bitmapRelative) ||
                        !isSafeRelativePath(timelineRelative) ||
                        !isSafeRelativePath(shapeRelative)
                    ) return null

                    val sourceInfo = NativeSpriteSource(
                        spriteKey = spriteKey,
                        source = source,
                        sourceSha256 = hash,
                        bitmapManifestPath = "$parent/$bitmapRelative",
                        timelineManifestPath = "$parent/$timelineRelative",
                        shapeManifestPath = "$parent/$shapeRelative",
                        bitmapCount = record.optInt("bitmap_count", -1),
                        spriteCount = record.optInt("sprite_count", -1),
                        shapeCount = record.optInt("shape_count", -1),
                        unsupportedShapeCount = record.optInt("shape_unsupported_count", -1)
                    )
                    if (sourceInfo.bitmapCount < 0 || sourceInfo.spriteCount < 0 ||
                        sourceInfo.shapeCount < 0 || sourceInfo.unsupportedShapeCount < 0 ||
                        indexed.put(spriteKey, sourceInfo) != null
                    ) return null
                }
                NativeSpriteCatalog(indexed)
            } catch (_: Exception) {
                null
            }
        }

        private fun isSafeRelativePath(value: String): Boolean {
            if (value.isBlank() || value.startsWith("/") || value.contains('\\')) return false
            return value.split('/').all { part ->
                part.isNotBlank() && part != "." && part != ".."
            }
        }

        private fun isSha256(value: String): Boolean =
            value.length == 64 && value.all { it in '0'..'9' || it.lowercaseChar() in 'a'..'f' }
    }
}
