package com.socialwars.nativehost

internal object NativeBridge {
    init {
        System.loadLibrary("social_wars_native_engine")
        System.loadLibrary("social_wars_android")
    }

    /** Stateful native gameplay session API. */
    external fun createSession(
        width: Int,
        height: Int,
        resources: LongArray
    ): Long

    external fun loadSession(saveJson: ByteArray): Long
    external fun destroySession(handle: Long)

    /** Returns a positive instance ID, or a negative native status code. */
    external fun placeBuilding(
        handle: Long, definitionId: Long, x: Int, y: Int, rotationQuadrants: Int,
        placedAtUnixSeconds: Long
    ): Long

    /** Relocate a placed building without resetting its timers or identity. */
    external fun moveBuilding(handle: Long, instanceId: Long, x: Int, y: Int): Int

    /** Returns a positive instance ID, or a negative native status code. */
    external fun spawnUnit(
        handle: Long, definitionId: Long, x: Int, y: Int, owner: Int
    ): Long

    /** Player-facing training path; checks level and the placed training facility. */
    external fun trainUnit(
        handle: Long, definitionId: Long, x: Int, y: Int, owner: Int,
        nowUnixSeconds: Long
    ): Long

    /** Assign a source-configured production shift to one worker and resource depot. */
    external fun assignWorker(
        handle: Long, workerId: Long, buildingId: Long, owner: Int,
        optionIndex: Int, nowUnixSeconds: Long
    ): Int

    /** Returns [status, amount, resourceCode, buildingId, remainingSeconds]. */
    external fun claimWorkerProduction(
        handle: Long, workerId: Long, nowUnixSeconds: Long
    ): LongArray?

    /** Add an item from an authoritative in-game reward or quest result. */
    external fun addInventoryItem(handle: Long, itemId: Long, quantity: Int): Int

    /** Consume inventory in an authoritative game transaction. */
    external fun removeInventoryItem(handle: Long, itemId: Long, quantity: Int): Int

    /** Returns the target catalogue ID when the upgrade succeeds, or a negative status. */
    external fun upgradeBuilding(handle: Long, instanceId: Long, nowUnixSeconds: Long): Long

    external fun orderMove(handle: Long, unitId: Long, x: Int, y: Int): Int
    external fun orderAttack(handle: Long, unitId: Long, targetBuildingId: Long): Int
    external fun collectBuilding(handle: Long, buildingId: Long, nowUnixSeconds: Long): LongArray?
    external fun advanceSessionTick(handle: Long): Int
    external fun saveSession(handle: Long): ByteArray?
    external fun snapshotSession(handle: Long): ByteArray?
    /** Cached source catalogue for the dynamic build and training palettes. */
    external fun catalogSession(handle: Long): ByteArray?

    external fun loadLegacySession(saveJson: ByteArray): Long
    external fun collectAllReady(handle: Long, nowUnixSeconds: Long): Long
    external fun buyInventoryItem(handle: Long, itemId: Long, quantity: Int): Int
    external fun enqueueTraining(
        handle: Long, definitionId: Long, x: Int, y: Int, owner: Int, nowUnixSeconds: Long
    ): Long
    external fun cancelTraining(handle: Long, queueId: Long): Int
    external fun orderAttackUnit(handle: Long, unitId: Long, targetUnitId: Long): Int
    external fun startResearch(handle: Long, techIdUtf8: ByteArray, nowUnixSeconds: Long): Int
    external fun cancelResearch(handle: Long): Int
    external fun startCampaign(handle: Long, stageId: Int, nowUnixSeconds: Long): Int
    external fun finishCampaign(handle: Long, nowUnixSeconds: Long): Int
    external fun claimGoal(handle: Long, goalId: Long): Long
    external fun worldChecksum(handle: Long): Long
    external fun applyCommandJson(handle: Long, commandJson: ByteArray): LongArray?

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

    /** Write screen x/y into a caller-owned two-element array to avoid JNI result allocations. */
    external fun projectInto(
        centerX: Float,
        centerY: Float,
        zoom: Float,
        viewportWidth: Int,
        viewportHeight: Int,
        tileWidth: Float,
        tileHeight: Float,
        worldX: Float,
        worldY: Float,
        output: FloatArray
    ): Boolean
}
