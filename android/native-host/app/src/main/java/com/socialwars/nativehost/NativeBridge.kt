package com.socialwars.nativehost

internal object NativeBridge {
    init {
        System.loadLibrary("social_wars_native_engine")
        System.loadLibrary("social_wars_android")
    }

    external fun protocolVersion(): Int

    /** 0 means valid; negative values follow the Rust C ABI validation contract. */
    external fun validateBitmapManifest(manifest: ByteArray): Int
    external fun validateTimelineManifest(manifest: ByteArray): Int

    /** Returns the deterministic atlas layout JSON, or null when validation/layout fails. */
    external fun buildAtlasLayout(manifest: ByteArray, maxTextureSize: Int, padding: Int): ByteArray?

    external fun projectGrid(
        centerX: Float, centerY: Float, zoom: Float,
        viewportWidth: Int, viewportHeight: Int,
        tileWidth: Float, tileHeight: Float,
        worldX: FloatArray, worldY: FloatArray
    ): FloatArray?

    /** Returns screen x/y in pixels, or null if the native camera rejects the input. */
    external fun project(
        centerX: Float,
        centerY: Float,
        zoom: Float,
        viewportWidth: Int,
        viewportHeight: Int,
        tileWidth: Float,
        tileHeight: Float,
        worldX: Float,
        worldY: Float
    ): FloatArray?
}
