package com.socialwars.nativehost

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable

/** Loads only the curated original UI artwork packaged by the native asset task. */
internal object NativeUiAssets {
    private const val ASSET_ROOT = "socialwars/ui/"
    private const val MAX_FILE_BYTES = 8 * 1024 * 1024
    private const val MAX_DECODED_PIXELS = 16_000_000L
    private val cache = LinkedHashMap<String, Bitmap>(24, 0.75f, true)

    @Synchronized
    fun drawable(context: Context, relativePath: String): Drawable? {
        if (!isSafeRelativePath(relativePath)) return null
        val cached = cache[relativePath]
        if (cached != null && !cached.isRecycled) {
            return BitmapDrawable(context.resources, cached)
        }

        val bytes = try {
            context.assets.open(ASSET_ROOT + relativePath).use { input ->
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
        cache[relativePath] = bitmap
        return BitmapDrawable(context.resources, bitmap)
    }

    private fun isSafeRelativePath(value: String): Boolean {
        if (value.isBlank() || value.startsWith("/") || value.contains('\\')) return false
        return value.split('/').all { part ->
            part.isNotBlank() && part != "." && part != ".."
        }
    }
}
