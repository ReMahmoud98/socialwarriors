package com.socialwars.nativehost

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable

/** Loads curated original Social Wars UI textures and source-matched sprite thumbnails. */
internal object NativeUiAssets {
    private const val UI_ROOT = "socialwars/ui/"
    private const val THUMBNAIL_ROOT = "socialwars/sprite-thumbnails/"
    private const val MAX_FILE_BYTES = 8 * 1024 * 1024
    private const val MAX_DECODED_PIXELS = 16_000_000L
    private val cache = LinkedHashMap<String, Bitmap>(96, 0.75f, true)

    @Synchronized
    fun drawable(context: Context, relativePath: String): Drawable? =
        loadFromRoot(context, UI_ROOT, relativePath)

    @Synchronized
    fun spriteThumbnail(context: Context, spriteKey: String): Drawable? {
        if (!isSafeRelativePath(spriteKey) || spriteKey.contains('.')) return null
        return loadFromRoot(context, THUMBNAIL_ROOT, "$spriteKey.jpg")
    }

    private fun loadFromRoot(
        context: Context,
        root: String,
        relativePath: String
    ): Drawable? {
        if (!isSafeRelativePath(relativePath)) return null
        val cacheKey = root + relativePath
        val cached = cache[cacheKey]
        if (cached != null && !cached.isRecycled) {
            return BitmapDrawable(context.resources, cached)
        }

        val bytes = try {
            context.assets.open(cacheKey).use { input ->
                val data = input.readBytes()
                if (data.isEmpty() || data.size > MAX_FILE_BYTES) return null
                data
            }
        } catch (_: Exception) {
            return null
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 ||
            bounds.outWidth.toLong() * bounds.outHeight.toLong() > MAX_DECODED_PIXELS
        ) return null

        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
        cache[cacheKey] = bitmap
        return BitmapDrawable(context.resources, bitmap)
    }

    private fun isSafeRelativePath(value: String): Boolean {
        if (value.isBlank() || value.startsWith("/") || value.contains('\\')) return false
        return value.split('/').all { part ->
            part.isNotBlank() && part != "." && part != ".."
        }
    }
}
