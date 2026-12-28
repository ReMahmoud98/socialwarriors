package com.socialwars.nativehost

internal object NativeBridge {
    init {
        System.loadLibrary("social_wars_native_engine")
        System.loadLibrary("social_wars_android")
    }

    external fun protocolVersion(): Int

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
