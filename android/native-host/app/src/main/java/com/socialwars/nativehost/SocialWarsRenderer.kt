package com.socialwars.nativehost

import android.content.Context
import android.opengl.GLES20
import android.opengl.GLSurfaceView
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

internal class SocialWarsRenderer(
    private val context: Context,
    private var gameSession: NativeGameSession
) : GLSurfaceView.Renderer {
    private data class NativeSceneSprite(
        val instanceId: Long,
        val owner: Int,
        val spriteKey: String,
        val worldX: Float,
        val worldY: Float,
        val footprintWidth: Int,
        val footprintHeight: Int,
        val layer: Int,
        val animation: String,
        val health: Long = 0L,
        val maxHealth: Long = 0L,
        val domain: Int = 0,
        val constructionRemainingSeconds: Long? = null,
        val constructionTotalSeconds: Long? = null
    )
    private data class PlacementPreviewState(
        val definitionId: Long,
        val x: Int,
        val y: Int,
        val footprintWidth: Int,
        val footprintHeight: Int,
        val valid: Boolean
    )
    private companion object {
        const val MAX_TIMELINE_SPRITES = 500
        const val MAX_RUNTIME_ASSETS = 300
        const val MAX_RUNTIME_SPRITE_ATLAS_PIXELS = 10_000_000L
        const val MAX_RUNTIME_FX_ATLAS_PIXELS = 2_000_000L
        const val MAX_RUNTIME_VECTOR_PIXELS = 2_500_000L
        const val MAX_RUNTIME_FX_VECTOR_PIXELS = 600_000L
        const val MAX_RUNTIME_VECTOR_SHAPES = 384
        const val MAX_RUNTIME_FX_VECTOR_SHAPES = 64
    }
    private data class RuntimeSpriteAsset(
        val source: NativeSpriteSource,
        val textureIds: IntArray,
        val regionsById: Map<Int, AtlasSpriteRegion>,
        val shapesById: Map<Int, RuntimeVectorShape>,
        val timelinePlayer: NativeTimelinePlayer?,
        val startNanos: Long
    )
    private data class ActiveCombatEffect(
        val spriteKey: String,
        val worldX: Float,
        val worldY: Float,
        val startNanos: Long,
        val durationNanos: Long
    )
    private data class RuntimeVectorShape(
        val textureId: Int,
        val width: Int,
        val height: Int,
        val xminTwips: Int,
        val yminTwips: Int,
        val xmaxTwips: Int,
        val ymaxTwips: Int,
        val endTextureId: Int = 0,
        val endXminTwips: Int = xminTwips,
        val endYminTwips: Int = yminTwips,
        val endXmaxTwips: Int = xmaxTwips,
        val endYmaxTwips: Int = ymaxTwips
    )
    private val textureVertexShader = """
        attribute vec2 aPosition;
        attribute vec2 aTexCoord;
        varying vec2 vTexCoord;
        void main() { gl_Position = vec4(aPosition, 0.0, 1.0); vTexCoord = aTexCoord; }
    """.trimIndent()
    private val textureFragmentShader = """
        precision mediump float;
        varying vec2 vTexCoord;
        uniform sampler2D uTexture;
        uniform vec4 uColorMultiply;
        uniform vec4 uColorAdd;
        void main() {
            // Android Bitmap uploads are premultiplied-alpha. Apply SWF color
            // transforms in straight-alpha space, then premultiply for blending.
            vec4 sampled = texture2D(uTexture, vTexCoord);
            vec3 straightRgb = sampled.a > 0.0001 ? sampled.rgb / sampled.a : vec3(0.0);
            vec4 straightColor = vec4(straightRgb, sampled.a);
            vec4 transformed = clamp(straightColor * uColorMultiply + uColorAdd, 0.0, 1.0);
            gl_FragColor = vec4(transformed.rgb * transformed.a, transformed.a);
        }
    """.trimIndent()
    private var textureProgram = 0
    private var texturePositionHandle = 0
    private var textureCoordHandle = 0
    private var textureSamplerHandle = 0
    private var textureColorMultiplyHandle = 0
    private var textureColorAddHandle = 0
    private var atlasTextures = IntArray(0)
    private var atlasRegions: List<AtlasSpriteRegion> = emptyList()
    private var atlasRegionsById: Map<Int, AtlasSpriteRegion> = emptyMap()
    private var timelinePlayer: NativeTimelinePlayer? = null
    private var timelineStartNanos = 0L
    private var runtimeSpriteAssets: List<RuntimeSpriteAsset> = emptyList()
    private var runtimeSpriteAssetsByKey: Map<String, RuntimeSpriteAsset> = emptyMap()
    @Volatile private var mapWidth = 20
    @Volatile private var mapHeight = 20
    private var gridWorldX = FloatArray(21 * 21) { index -> (index / 21).toFloat() }
    private var gridWorldY = FloatArray(21 * 21) { index -> (index % 21).toFloat() }
    private var gridScreenPoints = Array(21 * 21) { FloatArray(2) }
    private var nativeSceneSprites: List<NativeSceneSprite> = emptyList()
    private val activeCombatEffects = ArrayList<ActiveCombatEffect>()
    private var selectedUnitInstanceIds: Set<Long> = emptySet()
    @Volatile private var placementPreview: PlacementPreviewState? = null
    private val processedCombatEvents = LinkedHashSet<String>()
    private var lastSessionSnapshotNanos = 0L
    private var lastSimulationTickNanos = 0L
    private var lastSnapshotEmitNanos = 0L
    private var lastResourceStatus: String? = null
    var onWorldStatus: ((String) -> Unit)? = null
    var onCombatSound: ((String) -> Unit)? = null
    var onSnapshotUpdated: ((org.json.JSONObject) -> Unit)? = null
    private val vertexShader = """
        attribute vec2 aPosition;
        attribute vec4 aColor;
        varying vec4 vColor;
        void main() { gl_Position = vec4(aPosition, 0.0, 1.0); vColor = aColor; }
    """.trimIndent()
    private val fragmentShader = """
        precision mediump float;
        varying vec4 vColor;
        void main() { gl_FragColor = vColor; }
    """.trimIndent()

    private var program = 0
    private var positionHandle = 0
    private var colorHandle = 0
    private var width = 1
    private var height = 1
    private var centerX = 10f
    private var centerY = 10f
    private var zoom = 0.55f
    private val tileWidth = 64f
    private val tileHeight = 32f
    private val worldGeometry = FloatGeometry(44_800)
    private val constructionGeometry = FloatGeometry(2_048)
    private val overlayGeometry = FloatGeometry(2_048)
    private val placementPreviewGeometry = FloatGeometry(512)
    private val timelineBatchGeometry = FloatGeometry(MAX_TIMELINE_SPRITES * 24)
    private lateinit var timelineBatchBuffer: FloatBuffer
    // Reuse selection-highlight geometry and projected corners between frames.
    private val selectedHighlightGeometry = FloatGeometry(96)
    private val selectedHighlightColor = floatArrayOf(1f, 0.76f, 0.22f, 0.96f)
    private val enemyMarkerColor = floatArrayOf(0.95f, 0.24f, 0.24f, 0.85f)
    private val neutralMarkerColor = floatArrayOf(0.95f, 0.72f, 0.18f, 0.80f)
    private val shadowColor = floatArrayOf(0.02f, 0.04f, 0.06f, 0.52f)
    private val previewValidFillColor = floatArrayOf(0.18f, 0.82f, 0.42f, 0.34f)
    private val previewValidEdgeColor = floatArrayOf(0.28f, 0.96f, 0.52f, 0.95f)
    private val previewInvalidFillColor = floatArrayOf(0.88f, 0.22f, 0.22f, 0.38f)
    private val previewInvalidEdgeColor = floatArrayOf(1f, 0.34f, 0.34f, 0.95f)
    private val healthBarBgColor = floatArrayOf(0.05f, 0.07f, 0.09f, 0.90f)
    private val healthBarSelfColor = floatArrayOf(0.22f, 0.84f, 0.44f, 0.96f)
    private val healthBarEnemyColor = floatArrayOf(0.92f, 0.26f, 0.24f, 0.96f)
    private val selectedHighlightPoints = Array(4) { FloatArray(2) }
    private val constructionLeftPoint = FloatArray(2)
    private val constructionRightPoint = FloatArray(2)
    private val timelineBatchAnchorPoint = FloatArray(2)
    private val vectorShapeAnchorPoint = FloatArray(2)
    private val timelineSpriteAnchorPoint = FloatArray(2)
    private val atlasSpriteAnchorPoint = FloatArray(2)
    private val constructionBackgroundColor = floatArrayOf(0.035f, 0.055f, 0.07f, 0.92f)
    private val constructionProgressColor = floatArrayOf(0.20f, 0.72f, 0.48f, 1f)
    private val lightTileColor = floatArrayOf(0.19f, 0.29f, 0.27f, 1f)
    private val darkTileColor = floatArrayOf(0.22f, 0.32f, 0.30f, 1f)
    private val gridEdgeColor = floatArrayOf(0.34f, 0.49f, 0.48f, 1f)
    private lateinit var worldPositionBuffer: FloatBuffer
    private lateinit var worldColorBuffer: FloatBuffer
    private lateinit var solidPositionBuffer: FloatBuffer
    private lateinit var solidColorBuffer: FloatBuffer
    private var gridGeometryDirty = true

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        GLES20.glClearColor(0.035f, 0.075f, 0.11f, 1f)
        worldPositionBuffer = emptyFloatBuffer(15_000)
        worldColorBuffer = emptyFloatBuffer(30_000)
        solidPositionBuffer = emptyFloatBuffer(4_096)
        solidColorBuffer = emptyFloatBuffer(8_192)
        timelineBatchBuffer = emptyFloatBuffer(MAX_TIMELINE_SPRITES * 24)
        gridGeometryDirty = true
        program = GLES20.glCreateProgram().also {
            val vertex = compile(GLES20.GL_VERTEX_SHADER, vertexShader)
            val fragment = compile(GLES20.GL_FRAGMENT_SHADER, fragmentShader)
            GLES20.glAttachShader(it, vertex)
            GLES20.glAttachShader(it, fragment)
            GLES20.glLinkProgram(it)
            val status = IntArray(1)
            GLES20.glGetProgramiv(it, GLES20.GL_LINK_STATUS, status, 0)
            check(status[0] == GLES20.GL_TRUE) { GLES20.glGetProgramInfoLog(it) }
            GLES20.glDeleteShader(vertex)
            GLES20.glDeleteShader(fragment)
        }
        positionHandle = GLES20.glGetAttribLocation(program, "aPosition")
        colorHandle = GLES20.glGetAttribLocation(program, "aColor")
        textureProgram = GLES20.glCreateProgram().also {
            val vertex = compile(GLES20.GL_VERTEX_SHADER, textureVertexShader)
            val fragment = compile(GLES20.GL_FRAGMENT_SHADER, textureFragmentShader)
            GLES20.glAttachShader(it, vertex)
            GLES20.glAttachShader(it, fragment)
            GLES20.glLinkProgram(it)
            val status = IntArray(1)
            GLES20.glGetProgramiv(it, GLES20.GL_LINK_STATUS, status, 0)
            check(status[0] == GLES20.GL_TRUE) { GLES20.glGetProgramInfoLog(it) }
            GLES20.glDeleteShader(vertex)
            GLES20.glDeleteShader(fragment)
        }
        texturePositionHandle = GLES20.glGetAttribLocation(textureProgram, "aPosition")
        textureCoordHandle = GLES20.glGetAttribLocation(textureProgram, "aTexCoord")
        textureSamplerHandle = GLES20.glGetUniformLocation(textureProgram, "uTexture")
        textureColorMultiplyHandle = GLES20.glGetUniformLocation(textureProgram, "uColorMultiply")
        textureColorAddHandle = GLES20.glGetUniformLocation(textureProgram, "uColorAdd")
        if (!loadRuntimeSpriteCatalog()) {
            loadTextureAtlas()
            timelinePlayer = NativeTimelinePlayer.load(context.assets)
            timelineStartNanos = System.nanoTime()
        }
    }

    override fun onSurfaceChanged(gl: GL10?, w: Int, h: Int) {
        width = max(1, w)
        height = max(1, h)
        clampCameraCenter()
        gridGeometryDirty = true
        GLES20.glViewport(0, 0, width, height)
    }

    override fun onDrawFrame(gl: GL10?) {
        GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
        if (program == 0) return
        // The static board geometry changes only when the camera, viewport, or world dimensions change.
        if (gridGeometryDirty) {
            val w = mapWidth
            val h = mapHeight
            val stride = h + 1
            val vertices = worldGeometry
            vertices.clear()
            val projected = NativeBridge.projectGrid(
                centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                gridWorldX, gridWorldY
            ) ?: return
            for (index in gridScreenPoints.indices) {
                val source = index * 2
                val point = gridScreenPoints[index]
                point[0] = projected[source] / width * 2f - 1f
                point[1] = 1f - projected[source + 1] / height * 2f
            }
            fun gridPoint(x: Int, y: Int): FloatArray = gridScreenPoints[x * stride + y]

            for (y in 0 until h) for (x in 0 until w) {
                val p0 = gridPoint(x, y)
                val p1 = gridPoint(x + 1, y)
                val p2 = gridPoint(x + 1, y + 1)
                val p3 = gridPoint(x, y + 1)
                quad(
                    vertices, p0, p1, p2, p3,
                    if ((x + y) % 2 == 0) lightTileColor else darkTileColor
                )
            }
            // Draw each shared grid edge once instead of drawing all four edges for every tile.
            for (y in 0..h) for (x in 0 until w) {
                line(vertices, gridPoint(x, y), gridPoint(x + 1, y), gridEdgeColor)
            }
            for (x in 0..w) for (y in 0 until h) {
                line(vertices, gridPoint(x, y), gridPoint(x, y + 1), gridEdgeColor)
            }

            // Prefer actual SWF-extracted bitmap sprites when the asset package is present.
            if (runtimeSpriteAssets.isEmpty() && (atlasTextures.isEmpty() || atlasRegions.isEmpty())) {
                marker(vertices, 3f, 3f, 0.48f, 0.67f, 0.72f)
                marker(vertices, 8f, 5f, 0.78f, 0.48f, 0.24f)
            }

            ensureWorldBuffers(vertices.size / 6)
            vertices.writeSeparate(worldPositionBuffer, worldColorBuffer)
            gridGeometryDirty = false
        }
        val vertexCount = worldGeometry.size / 6
        GLES20.glUseProgram(program)
        GLES20.glEnableVertexAttribArray(positionHandle)
        GLES20.glEnableVertexAttribArray(colorHandle)
        GLES20.glVertexAttribPointer(positionHandle, 2, GLES20.GL_FLOAT, false, 0, worldPositionBuffer)
        GLES20.glVertexAttribPointer(colorHandle, 4, GLES20.GL_FLOAT, false, 0, worldColorBuffer)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, vertexCount)
        GLES20.glDisableVertexAttribArray(positionHandle)
        if (runtimeSpriteAssets.isNotEmpty()) {
            val now = System.nanoTime()
            updateNativeSessionScene(now)
            val assetsByKey = runtimeSpriteAssetsByKey
            val constructionVertices = constructionGeometry
            constructionVertices.clear()
            val overlays = overlayGeometry
            overlays.clear()

            // First pass: air-unit ground shadows and enemy/neutral territory markers under sprites.
            for (item in nativeSceneSprites) {
                val isUnit = item.layer == 1 || item.layer == 2
                if (isUnit && item.domain == 1) {
                    appendGroundShadow(overlays, item.worldX, item.worldY)
                }
                if (item.owner == 2 || item.owner == 3) {
                    val color = if (item.owner == 2) enemyMarkerColor else neutralMarkerColor
                    appendFootprintBorder(
                        overlays,
                        item.worldX,
                        item.worldY,
                        item.footprintWidth.toFloat(),
                        item.footprintHeight.toFloat(),
                        color
                    )
                }
            }
            drawSolidGeometry(overlays)
            overlays.clear()

            for (item in nativeSceneSprites) {
                // Air units hover visually above their tile along the vertical isometric screen axis.
                val isUnit = item.layer == 1 || item.layer == 2
                val renderX = if (isUnit && item.domain == 1) item.worldX - 0.45f else item.worldX
                val renderY = if (isUnit && item.domain == 1) item.worldY - 0.45f else item.worldY
                val asset = assetsByKey[item.spriteKey]
                if (asset != null) {
                    val instances = asset.timelinePlayer
                        ?.frameAt(now - asset.startNanos, item.animation)
                        .orEmpty()
                    if (instances.isNotEmpty()) {
                        drawTimelineBatch(
                            instances, renderX, renderY,
                            asset.textureIds, asset.regionsById, asset.shapesById
                        )
                    } else {
                        asset.regionsById.values.firstOrNull()?.let { region ->
                            drawAtlasSprite(
                                region, renderX, renderY,
                                asset.textureIds
                            )
                        }
                    }
                }
                if (item.constructionRemainingSeconds != null) {
                    appendConstructionProgress(constructionVertices, item)
                }
                if (item.maxHealth > 0L && (item.health < item.maxHealth || item.owner == 2)) {
                    appendHealthBar(overlays, item, renderX, renderY)
                }
            }
            drawSolidGeometry(constructionVertices)
            drawSolidGeometry(overlays)

            val effectIterator = activeCombatEffects.iterator()
            while (effectIterator.hasNext()) {
                val effect = effectIterator.next()
                val elapsed = now - effect.startNanos
                if (elapsed < 0L || elapsed >= effect.durationNanos) {
                    effectIterator.remove()
                    continue
                }
                val asset = assetsByKey[effect.spriteKey]
                if (asset == null) {
                    effectIterator.remove()
                    continue
                }
                val instances = asset.timelinePlayer?.frameAt(elapsed).orEmpty()
                if (instances.isNotEmpty()) {
                    drawTimelineBatch(
                        instances, effect.worldX, effect.worldY,
                        asset.textureIds, asset.regionsById, asset.shapesById
                    )
                }
            }
        } else if (atlasTextures.isNotEmpty() && atlasRegions.isNotEmpty()) {
            val player = timelinePlayer
            if (player != null) {
                player.frameAt(System.nanoTime() - timelineStartNanos)
                    .take(MAX_TIMELINE_SPRITES)
                    .forEach { instance -> drawTimelineSprite(instance, 5f, 5f) }
            } else {
                atlasRegions.take(2).forEachIndexed { index, region ->
                    drawAtlasSprite(region, if (index == 0) 3f else 8f, if (index == 0) 3f else 5f)
                }
            }
        }
        drawPlacementPreview()
        drawSelectedUnitHighlight()
        GLES20.glDisableVertexAttribArray(colorHandle)
    }


    fun replaceSession(next: NativeGameSession) {
        gameSession = next
        nativeSceneSprites = emptyList()
        activeCombatEffects.clear()
        processedCombatEvents.clear()
        selectedUnitInstanceIds = emptySet()
        placementPreview = null
        lastResourceStatus = null
        lastSessionSnapshotNanos = 0L
        lastSimulationTickNanos = 0L
        lastSnapshotEmitNanos = 0L
        gridGeometryDirty = true
    }


    fun setSelectedUnit(instanceId: Long?) {
        selectedUnitInstanceIds = if (instanceId == null) emptySet() else setOf(instanceId)
    }

    fun setSelectedUnits(instanceIds: Collection<Long>) {
        selectedUnitInstanceIds = instanceIds.toSet()
    }

    fun clearPlacementPreview() {
        placementPreview = null
    }

    fun previewBuildingAt(
        screenX: Float,
        screenY: Float,
        definitionId: Long,
        rotationQuadrants: Int
    ): Triple<Int, Int, Boolean>? {
        updateNativeSessionScene(System.nanoTime())
        val cell = screenToWorldCell(screenX, screenY) ?: return null
        return updatePlacementPreviewAtCell(cell.first, cell.second, definitionId, rotationQuadrants)
    }

    fun rotatePlacementPreview(
        definitionId: Long,
        rotationQuadrants: Int
    ): Triple<Int, Int, Boolean>? {
        val current = placementPreview ?: return null
        return updatePlacementPreviewAtCell(current.x, current.y, definitionId, rotationQuadrants)
    }

    fun currentPlacementCell(): Pair<Int, Int>? = placementPreview?.let { it.x to it.y }

    private fun updatePlacementPreviewAtCell(
        x: Int,
        y: Int,
        definitionId: Long,
        rotationQuadrants: Int
    ): Triple<Int, Int, Boolean> {
        val base = gameSession.buildingFootprint(definitionId) ?: (1 to 1)
        val rotated = (rotationQuadrants and 1) == 1
        val fpW = if (rotated) base.second else base.first
        val fpH = if (rotated) base.first else base.second
        val valid = isFootprintClear(x, y, fpW, fpH)
        placementPreview = PlacementPreviewState(
            definitionId = definitionId,
            x = x,
            y = y,
            footprintWidth = fpW,
            footprintHeight = fpH,
            valid = valid
        )
        return Triple(x, y, valid)
    }

    private fun isFootprintClear(x: Int, y: Int, w: Int, h: Int): Boolean {
        if (w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > mapWidth || y + h > mapHeight) {
            return false
        }
        val right = x + w
        val bottom = y + h
        for (item in nativeSceneSprites) {
            if (item.layer == 0) {
                val bx = item.worldX.toInt()
                val by = item.worldY.toInt()
                if (x < bx + item.footprintWidth && right > bx &&
                    y < by + item.footprintHeight && bottom > by
                ) {
                    return false
                }
            } else if (item.layer == 1 || (item.layer == 2 && item.domain != 1)) {
                val ux = item.worldX.roundToInt()
                val uy = item.worldY.roundToInt()
                if (ux in x until right && uy in y until bottom) {
                    return false
                }
            }
        }
        return true
    }

    fun confirmPlacementPreview(definitionId: Long, rotationQuadrants: Int): String {
        val preview = placementPreview ?: return "اضغط على الخريطة أولاً لمعاينة موقع البناء"
        return try {
            val instanceId = gameSession.placeBuilding(
                definitionId, preview.x, preview.y, rotationQuadrants
            )
            placementPreview = null
            "تم وضع المبنى $instanceId في ${preview.x}, ${preview.y}"
        } catch (error: Exception) {
            error.message ?: "تعذر وضع المبنى"
        }
    }

    /**
     * Hit-test the currently displayed unit animation bounds, not arbitrary grid cells.
     * This uses the same flattened SWF transforms and scale as the renderer.
     */
    fun selectUnitAt(screenX: Float, screenY: Float): Long? {
        if (!screenX.isFinite() || !screenY.isFinite()) return null
        val now = System.nanoTime()
        updateNativeSessionScene(now)
        var bestId: Long? = null
        var bestDistance = Float.POSITIVE_INFINITY
        val padding = 12f * context.resources.displayMetrics.density

        for (item in nativeSceneSprites.asReversed()) {
            if ((item.layer != 1 && item.layer != 2) || item.owner != 1) continue
            val bounds = spriteHitBounds(item, now) ?: continue
            val dx = when {
                screenX < bounds[0] -> bounds[0] - screenX
                screenX > bounds[2] -> screenX - bounds[2]
                else -> 0f
            }
            val dy = when {
                screenY < bounds[1] -> bounds[1] - screenY
                screenY > bounds[3] -> screenY - bounds[3]
                else -> 0f
            }
            val distance = dx * dx + dy * dy
            if (distance <= padding * padding && distance < bestDistance) {
                bestDistance = distance
                bestId = item.instanceId
            }
        }
        return bestId
    }

    private fun spriteHitBounds(item: NativeSceneSprite, nowNanos: Long): FloatArray? {
        val anchor = NativeBridge.project(
            centerX, centerY, zoom, width, height, tileWidth, tileHeight,
            item.worldX, item.worldY
        ) ?: return null
        val asset = runtimeSpriteAssetsByKey[item.spriteKey]
        val scale = zoom.coerceIn(0.55f, 2.5f) * 0.42f
        var minX = Double.POSITIVE_INFINITY
        var minY = Double.POSITIVE_INFINITY
        var maxX = Double.NEGATIVE_INFINITY
        var maxY = Double.NEGATIVE_INFINITY

        fun include(point: Pair<Double, Double>) {
            val x = point.first / 20.0 * scale
            val y = point.second / 20.0 * scale
            minX = min(minX, x)
            minY = min(minY, y)
            maxX = max(maxX, x)
            maxY = max(maxY, y)
        }

        if (asset != null) {
            val instances = asset.timelinePlayer?.frameAt(nowNanos - asset.startNanos, item.animation).orEmpty()
            for (instance in instances.take(MAX_TIMELINE_SPRITES)) {
                val region = asset.regionsById[instance.characterId]
                val shape = asset.shapesById[instance.characterId]
                val x0: Double
                val y0: Double
                val x1: Double
                val y1: Double
                if (region != null) {
                    x0 = 0.0
                    y0 = 0.0
                    x1 = region.width * 20.0
                    y1 = region.height * 20.0
                } else if (shape != null) {
                    x0 = shape.xminTwips.toDouble()
                    y0 = shape.yminTwips.toDouble()
                    x1 = shape.xmaxTwips.toDouble()
                    y1 = shape.ymaxTwips.toDouble()
                } else {
                    continue
                }
                include(instance.transform.point(x0, y0))
                include(instance.transform.point(x1, y0))
                include(instance.transform.point(x1, y1))
                include(instance.transform.point(x0, y1))
            }
            if (minX == Double.POSITIVE_INFINITY) {
                val region = asset.regionsById.values.firstOrNull()
                if (region != null) {
                    minX = 0.0
                    minY = 0.0
                    maxX = region.width * scale.toDouble()
                    maxY = region.height * scale.toDouble()
                }
            }
        }

        if (minX == Double.POSITIVE_INFINITY || minY == Double.POSITIVE_INFINITY ||
            maxX <= minX || maxY <= minY
        ) {
            val fallbackHalfWidth = 22f * context.resources.displayMetrics.density
            val fallbackHeight = 42f * context.resources.displayMetrics.density
            return floatArrayOf(
                anchor[0] - fallbackHalfWidth,
                anchor[1] - fallbackHeight,
                anchor[0] + fallbackHalfWidth,
                anchor[1] + 8f * context.resources.displayMetrics.density
            )
        }

        val left = anchor[0] + minX.toFloat()
        val right = anchor[0] + maxX.toFloat()
        val top = anchor[1] - maxY.toFloat()
        val bottom = anchor[1] - minY.toFloat()
        if (!left.isFinite() || !top.isFinite() || !right.isFinite() || !bottom.isFinite()) return null
        return floatArrayOf(left, top, right, bottom)
    }

    private fun drawSelectedUnitHighlight() {
        if (selectedUnitInstanceIds.isEmpty()) return
        for (selected in selectedUnitInstanceIds) {
            val item = nativeSceneSprites.firstOrNull {
                it.instanceId == selected && (it.layer == 1 || it.layer == 2)
            } ?: continue
            val x = if (item.domain == 1) item.worldX - 0.45f else item.worldX
            val y = if (item.domain == 1) item.worldY - 0.45f else item.worldY
            val p0 = selectedHighlightPoints[0]
            val p1 = selectedHighlightPoints[1]
            val p2 = selectedHighlightPoints[2]
            val p3 = selectedHighlightPoints[3]
            if (!projectInto(x, y, p0)
                || !projectInto(x + 1f, y, p1)
                || !projectInto(x + 1f, y + 1f, p2)
                || !projectInto(x, y + 1f, p3)
            ) continue

            val geometry = selectedHighlightGeometry
            geometry.clear()
            val color = selectedHighlightColor
            line(geometry, p0, p1, color)
            line(geometry, p1, p2, color)
            line(geometry, p2, p3, color)
            line(geometry, p3, p0, color)
            drawSolidGeometry(geometry)
        }
    }

    private fun drawPlacementPreview() {
        val preview = placementPreview ?: return
        val x0 = preview.x.toFloat()
        val y0 = preview.y.toFloat()
        val x1 = (preview.x + preview.footprintWidth).toFloat()
        val y1 = (preview.y + preview.footprintHeight).toFloat()
        val p0 = selectedHighlightPoints[0]
        val p1 = selectedHighlightPoints[1]
        val p2 = selectedHighlightPoints[2]
        val p3 = selectedHighlightPoints[3]
        if (!projectInto(x0, y0, p0)
            || !projectInto(x1, y0, p1)
            || !projectInto(x1, y1, p2)
            || !projectInto(x0, y1, p3)
        ) return
        val fillColor = if (preview.valid) previewValidFillColor else previewInvalidFillColor
        val edgeColor = if (preview.valid) previewValidEdgeColor else previewInvalidEdgeColor
        val geom = placementPreviewGeometry
        geom.clear()
        quad(geom, p0, p1, p2, p3, fillColor)
        line(geom, p0, p1, edgeColor)
        line(geom, p1, p2, edgeColor)
        line(geom, p2, p3, edgeColor)
        line(geom, p3, p0, edgeColor)
        drawSolidGeometry(geom)
    }

    private fun appendGroundShadow(out: FloatGeometry, worldX: Float, worldY: Float) {
        val p0 = selectedHighlightPoints[0]
        val p1 = selectedHighlightPoints[1]
        val p2 = selectedHighlightPoints[2]
        val p3 = selectedHighlightPoints[3]
        if (!projectInto(worldX + 0.15f, worldY + 0.15f, p0)
            || !projectInto(worldX + 0.85f, worldY + 0.15f, p1)
            || !projectInto(worldX + 0.85f, worldY + 0.85f, p2)
            || !projectInto(worldX + 0.15f, worldY + 0.85f, p3)
        ) return
        quad(out, p0, p1, p2, p3, shadowColor)
    }

    private fun appendFootprintBorder(
        out: FloatGeometry,
        worldX: Float,
        worldY: Float,
        footprintW: Float,
        footprintH: Float,
        color: FloatArray
    ) {
        val p0 = selectedHighlightPoints[0]
        val p1 = selectedHighlightPoints[1]
        val p2 = selectedHighlightPoints[2]
        val p3 = selectedHighlightPoints[3]
        if (!projectInto(worldX, worldY, p0)
            || !projectInto(worldX + footprintW, worldY, p1)
            || !projectInto(worldX + footprintW, worldY + footprintH, p2)
            || !projectInto(worldX, worldY + footprintH, p3)
        ) return
        line(out, p0, p1, color)
        line(out, p1, p2, color)
        line(out, p2, p3, color)
        line(out, p3, p0, color)
    }

    private fun appendHealthBar(
        out: FloatGeometry,
        item: NativeSceneSprite,
        renderX: Float,
        renderY: Float
    ) {
        if (item.maxHealth <= 0L) return
        val left = constructionLeftPoint
        val right = constructionRightPoint
        val w = item.footprintWidth.toFloat()
        val h = item.footprintHeight.toFloat()
        if (!projectInto(renderX, renderY + h, left)
            || !projectInto(renderX + w, renderY + h, right)
        ) return
        val barWidth = ((right[0] - left[0]) * 0.72f).coerceIn(0.025f, 0.22f)
        val barLeft = (left[0] + right[0]) * 0.5f - barWidth * 0.5f
        val barBottom = max(left[1], right[1]) + if (item.layer == 1 || item.layer == 2) 0.055f else 0.032f
        val barHeight = 0.011f
        quad(
            out,
            barLeft, barBottom,
            barLeft + barWidth, barBottom,
            barLeft + barWidth, barBottom + barHeight,
            barLeft, barBottom + barHeight,
            healthBarBgColor
        )
        val ratio = (item.health.toFloat() / item.maxHealth.toFloat()).coerceIn(0f, 1f)
        val fillWidth = barWidth * ratio
        if (fillWidth > 0.002f) {
            val fillColor = if (item.owner == 1) healthBarSelfColor else healthBarEnemyColor
            quad(
                out,
                barLeft, barBottom,
                barLeft + fillWidth, barBottom,
                barLeft + fillWidth, barBottom + barHeight,
                barLeft, barBottom + barHeight,
                fillColor
            )
        }
    }

    fun orderMoveAt(screenX: Float, screenY: Float, unitId: Long): String {
        val destination = screenToWorldCell(screenX, screenY)
            ?: return "تعذر تحديد الخلية"
        return try {
            gameSession.orderMove(unitId, destination.first, destination.second)
            "تم إصدار أمر الحركة إلى ${destination.first}, ${destination.second}"
        } catch (error: Exception) {
            error.message ?: "تعذر تنفيذ أمر الحركة"
        }
    }

    fun orderGroupMoveAt(
        screenX: Float,
        screenY: Float,
        unitIds: List<Long>
    ): String {
        val destination = screenToWorldCell(screenX, screenY)
            ?: return "تعذر تحديد خلية الحركة الجماعية"
        return try {
            gameSession.orderGroupMove(unitIds, destination.first, destination.second)
            "تم إصدار حركة جماعية لـ ${unitIds.size} وحدات قرب ${destination.first}, ${destination.second}"
        } catch (error: Exception) {
            if (error is NativeGameCommandException) error.reason
            else error.message ?: "تعذر تنفيذ الحركة الجماعية"
        }
    }

    fun placeBuildingAt(
        screenX: Float,
        screenY: Float,
        definitionId: Long,
        rotationQuadrants: Int = 0
    ): String {
        val position = screenToWorldCell(screenX, screenY)
            ?: return "تعذر تحديد مكان البناء"
        return try {
            val instanceId = gameSession.placeBuilding(
                definitionId, position.first, position.second, rotationQuadrants
            )
            "تم وضع المبنى ${instanceId} في ${position.first}, ${position.second}"
        } catch (error: Exception) {
            error.message ?: "تعذر وضع المبنى"
        }
    }

    fun buildingInstanceAt(screenX: Float, screenY: Float): Long? {
        updateNativeSessionScene(System.nanoTime())
        val cell = screenToWorldCell(screenX, screenY)
        val directHit = cell?.let { point ->
            nativeSceneSprites.firstOrNull { item ->
                item.layer == 0 && item.owner == 1
                    && point.first >= item.worldX.toInt()
                    && point.second >= item.worldY.toInt()
                    && point.first < item.worldX.toInt() + item.footprintWidth
                    && point.second < item.worldY.toInt() + item.footprintHeight
            }
        }
        if (directHit != null) return directHit.instanceId

        val hitRadius = 48f * context.resources.displayMetrics.density
        var closestId: Long? = null
        var closestDistance = hitRadius * hitRadius
        for (item in nativeSceneSprites) {
            if (item.layer != 0 || item.owner != 1) continue
            val point = NativeBridge.project(
                centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                item.worldX + item.footprintWidth * 0.5f,
                item.worldY + item.footprintHeight * 0.5f
            ) ?: continue
            val dx = point[0] - screenX
            val dy = point[1] - screenY
            val distanceSquared = dx * dx + dy * dy
            if (distanceSquared < closestDistance) {
                closestDistance = distanceSquared
                closestId = item.instanceId
            }
        }
        return closestId
    }

    fun moveBuildingTo(screenX: Float, screenY: Float, instanceId: Long): String {
        val destination = screenToWorldCell(screenX, screenY)
            ?: return "تعذر تحديد الخلية الجديدة للمبنى"
        return try {
            gameSession.moveBuilding(instanceId, destination.first, destination.second)
            "تم نقل المبنى #$instanceId إلى ${destination.first}, ${destination.second}"
        } catch (error: Exception) {
            error.message ?: "تعذر نقل المبنى المحدد"
        }
    }

    fun assignWorkerAt(
        screenX: Float,
        screenY: Float,
        workerId: Long,
        optionIndex: Int,
        owner: Int
    ): String {
        updateNativeSessionScene(System.nanoTime())
        val tappedCell = screenToWorldCell(screenX, screenY)
        val directHit = tappedCell?.let { cell ->
            nativeSceneSprites.firstOrNull { item ->
                item.layer == 0 && item.owner == 1
                    && cell.first >= item.worldX.toInt()
                    && cell.second >= item.worldY.toInt()
                    && cell.first < item.worldX.toInt() + item.footprintWidth
                    && cell.second < item.worldY.toInt() + item.footprintHeight
            }
        }
        var closest: NativeSceneSprite? = null
        var closestDistance = 64f * 64f
        if (directHit == null) {
            for (item in nativeSceneSprites) {
                if (item.layer != 0 || item.owner != 1) continue
                val pixel = NativeBridge.project(
                    centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                    item.worldX + item.footprintWidth * 0.5f,
                    item.worldY + item.footprintHeight * 0.5f
                ) ?: continue
                val dx = pixel[0] - screenX
                val dy = pixel[1] - screenY
                val distanceSquared = dx * dx + dy * dy
                if (distanceSquared < closestDistance) {
                    closestDistance = distanceSquared
                    closest = item
                }
            }
        }
        val target = directHit ?: closest
            ?: return "لم يتم تحديد مبنى؛ اختر مصنع موارد"
        return try {
            gameSession.assignWorker(workerId, target.instanceId, optionIndex, owner)
            "بدأ عمل العامل #$workerId في المبنى #${target.instanceId}"
        } catch (error: Exception) {
            error.message ?: "تعذر إسناد العامل إلى المبنى"
        }
    }

    fun upgradeBuildingAt(screenX: Float, screenY: Float): String {
        updateNativeSessionScene(System.nanoTime())
        val tappedCell = screenToWorldCell(screenX, screenY)
        val directHit = tappedCell?.let { cell ->
            nativeSceneSprites.firstOrNull { item ->
                item.layer == 0 && item.owner == 1
                    && cell.first >= item.worldX.toInt()
                    && cell.second >= item.worldY.toInt()
                    && cell.first < item.worldX.toInt() + item.footprintWidth
                    && cell.second < item.worldY.toInt() + item.footprintHeight
            }
        }
        var closest: NativeSceneSprite? = null
        var closestDistance = 64f * 64f
        if (directHit == null) {
            for (item in nativeSceneSprites) {
                if (item.layer != 0 || item.owner != 1) continue
                val pixel = NativeBridge.project(
                    centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                    item.worldX + item.footprintWidth * 0.5f,
                    item.worldY + item.footprintHeight * 0.5f
                ) ?: continue
                val dx = pixel[0] - screenX
                val dy = pixel[1] - screenY
                val distanceSquared = dx * dx + dy * dy
                if (distanceSquared < closestDistance) {
                    closestDistance = distanceSquared
                    closest = item
                }
            }
        }
        val target = directHit ?: closest
            ?: return "لم يتم تحديد مبنى للترقية"
        return try {
            val targetDefinitionId = gameSession.upgradeBuilding(target.instanceId)
            "بدأت ترقية المبنى #${target.instanceId} إلى التعريف #$targetDefinitionId"
        } catch (error: Exception) {
            error.message ?: "تعذر ترقية المبنى المحدد"
        }
    }

    fun collectBuildingAt(screenX: Float, screenY: Float): String {
        updateNativeSessionScene(System.nanoTime())
        val tappedCell = screenToWorldCell(screenX, screenY)
        val directHit = tappedCell?.let { cell ->
            nativeSceneSprites.firstOrNull { item ->
                item.layer == 0 && item.owner == 1
                    && cell.first >= item.worldX.toInt()
                    && cell.second >= item.worldY.toInt()
                    && cell.first < item.worldX.toInt() + item.footprintWidth
                    && cell.second < item.worldY.toInt() + item.footprintHeight
            }
        }
        var closest: NativeSceneSprite? = null
        var closestDistance = 64f * 64f
        if (directHit == null) {
            for (item in nativeSceneSprites) {
                if (item.layer != 0 || item.owner != 1) continue
                val pixel = NativeBridge.project(
                    centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                    item.worldX + item.footprintWidth * 0.5f,
                    item.worldY + item.footprintHeight * 0.5f
                ) ?: continue
                val dx = pixel[0] - screenX
                val dy = pixel[1] - screenY
                val distanceSquared = dx * dx + dy * dy
                if (distanceSquared < closestDistance) {
                    closestDistance = distanceSquared
                    closest = item
                }
            }
        }
        val target = directHit ?: closest
            ?: return "لم يتم تحديد مبنى؛ اضغط على مبنى قابل للتحصيل"
        return try {
            val collected = gameSession.collectBuilding(target.instanceId)
            val remaining = collected.remaining?.let { " • المتبقي $it" } ?: ""
            val experience = if (collected.experience > 0L) " • +${collected.experience} خبرة" else ""
            "تم تحصيل +${collected.amount} ${collected.resource}$remaining$experience"
        } catch (error: Exception) {
            error.message ?: "هذا المبنى لا يملك مورداً متاحاً للتحصيل"
        }
    }

    fun orderAttackAt(screenX: Float, screenY: Float, unitId: Long): String {
        val now = System.nanoTime()
        updateNativeSessionScene(now)
        // First check if the player tapped directly on an enemy/neutral unit.
        var bestEnemyUnit: NativeSceneSprite? = null
        var bestUnitDist = Float.POSITIVE_INFINITY
        val padding = 16f * context.resources.displayMetrics.density
        for (item in nativeSceneSprites.asReversed()) {
            if ((item.layer != 1 && item.layer != 2) || item.owner == 1) continue
            val bounds = spriteHitBounds(item, now) ?: continue
            val dx = when {
                screenX < bounds[0] -> bounds[0] - screenX
                screenX > bounds[2] -> screenX - bounds[2]
                else -> 0f
            }
            val dy = when {
                screenY < bounds[1] -> bounds[1] - screenY
                screenY > bounds[3] -> screenY - bounds[3]
                else -> 0f
            }
            val dist = dx * dx + dy * dy
            if (dist <= padding * padding && dist < bestUnitDist) {
                bestUnitDist = dist
                bestEnemyUnit = item
            }
        }
        if (bestEnemyUnit != null) {
            return try {
                gameSession.orderAttackUnit(unitId, bestEnemyUnit.instanceId)
                "تم إصدار أمر الهجوم على الوحدة #${bestEnemyUnit.instanceId}"
            } catch (error: Exception) {
                error.message ?: "تعذر تنفيذ أمر الهجوم على الوحدة"
            }
        }

        val tappedCell = screenToWorldCell(screenX, screenY)
        val directHit = tappedCell?.let { cell ->
            nativeSceneSprites.firstOrNull { item ->
                item.layer == 0 && item.owner != 1
                    && cell.first >= item.worldX.toInt()
                    && cell.second >= item.worldY.toInt()
                    && cell.first < item.worldX.toInt() + item.footprintWidth
                    && cell.second < item.worldY.toInt() + item.footprintHeight
            }
        }
        var closest: NativeSceneSprite? = null
        var closestDistance = 64f * 64f
        if (directHit == null) {
            for (item in nativeSceneSprites) {
                if (item.layer != 0 || item.owner == 1) continue
                val pixel = NativeBridge.project(
                    centerX, centerY, zoom, width, height, tileWidth, tileHeight,
                    item.worldX + item.footprintWidth * 0.5f,
                    item.worldY + item.footprintHeight * 0.5f
                ) ?: continue
                val dx = pixel[0] - screenX
                val dy = pixel[1] - screenY
                val distanceSquared = dx * dx + dy * dy
                if (distanceSquared < closestDistance) {
                    closestDistance = distanceSquared
                    closest = item
                }
            }
        }
        val target = directHit ?: closest
            ?: return "لم يتم تحديد هدف؛ اضغط على مبنى أو وحدة معادية"
        return try {
            gameSession.orderAttack(unitId, target.instanceId)
            "تم إصدار أمر الهجوم على المبنى ${target.instanceId}"
        } catch (error: Exception) {
            error.message ?: "تعذر تنفيذ أمر الهجوم"
        }
    }

    private fun rebuildGridArrays(w: Int, h: Int) {
        val cols = w + 1
        val rows = h + 1
        val total = cols * rows
        gridWorldX = FloatArray(total) { index -> (index / rows).toFloat() }
        gridWorldY = FloatArray(total) { index -> (index % rows).toFloat() }
        gridScreenPoints = Array(total) { FloatArray(2) }
    }

    private fun screenToWorldCell(screenX: Float, screenY: Float): Pair<Int, Int>? {
        if (width <= 0 || height <= 0 || zoom <= 0f) return null
        val isoX = (screenX - width * 0.5f) / (tileWidth * zoom * 0.5f)
        val isoY = (screenY - height * 0.5f) / (tileHeight * zoom * 0.5f)
        val worldX = centerX + (isoX + isoY) * 0.5f
        val worldY = centerY + (isoY - isoX) * 0.5f
        if (!worldX.isFinite() || !worldY.isFinite()) return null
        val cellX = worldX.roundToInt()
        val cellY = worldY.roundToInt()
        if (cellX !in 0 until mapWidth || cellY !in 0 until mapHeight) return null
        return cellX to cellY
    }

    private fun updateNativeSessionScene(nowNanos: Long) {
        if (lastSimulationTickNanos == 0L ||
            nowNanos - lastSimulationTickNanos >= 500_000_000L
        ) {
            lastSimulationTickNanos = nowNanos
            try {
                gameSession.advanceTick()
            } catch (_: Exception) {
                // Keep the last valid scene if a simulation tick is rejected.
            }
        }
        if (lastSessionSnapshotNanos != 0L &&
            nowNanos - lastSessionSnapshotNanos < 150_000_000L
        ) return

        lastSessionSnapshotNanos = nowNanos
        try {
            val root = org.json.JSONObject(gameSession.snapshotJson())
            val snapWidth = root.optInt("width", 20).coerceIn(4, 64)
            val snapHeight = root.optInt("height", 20).coerceIn(4, 64)
            if (snapWidth != mapWidth || snapHeight != mapHeight) {
                mapWidth = snapWidth
                mapHeight = snapHeight
                rebuildGridArrays(snapWidth, snapHeight)
                centerX = snapWidth * 0.5f
                centerY = snapHeight * 0.5f
                clampCameraCenter()
                gridGeometryDirty = true
            }
            val resources = root.optJSONObject("resources")
            if (resources != null) {
                val level = root.optInt("level", 1)
                val levelName = root.optString("level_name", "Unknown")
                val remainingExperience = root.optLong("experience_to_next_level", -1L)
                val progression = if (remainingExperience >= 0L) {
                    " • المستوى $level ($levelName) • التالي $remainingExperience"
                } else {
                    " • المستوى $level ($levelName) • أقصى مستوى"
                }
                val constructing = root.optJSONArray("constructing_buildings")
                val constructionCount = constructing?.length() ?: 0
                var nearestConstructionSeconds: Long? = null
                if (constructing != null) {
                    for (index in 0 until constructionCount) {
                        val remaining = constructing.optJSONObject(index)
                            ?.optLong("remaining_seconds") ?: continue
                        if (nearestConstructionSeconds == null ||
                            remaining < nearestConstructionSeconds!!
                        ) {
                            nearestConstructionSeconds = remaining
                        }
                    }
                }
                val constructionStatus = if (constructionCount > 0) {
                    " • قيد الإنشاء: $constructionCount • أقرب اكتمال: ${nearestConstructionSeconds ?: 0}ث"
                } else {
                    ""
                }
                val collectionRecords = root.optJSONArray("collection_status")
                val readyCollections = if (collectionRecords == null) 0 else {
                    (0 until collectionRecords.length()).count { index ->
                        collectionRecords.optJSONObject(index)?.optBoolean("ready", false) == true
                    }
                }
                val collectionStatus = if (readyCollections > 0) {
                    " • مبانٍ جاهزة للتحصيل: $readyCollections"
                } else {
                    ""
                }
                val workerRecords = root.optJSONArray("worker_instances")
                var playerWorkerCount = 0
                var assignedWorkerCount = 0
                if (workerRecords != null) {
                    for (index in 0 until workerRecords.length()) {
                        val worker = workerRecords.optJSONObject(index) ?: continue
                        if (worker.optInt("owner", -1) != 1) continue
                        playerWorkerCount++
                        if (worker.optBoolean("assigned", false)) assignedWorkerCount++
                    }
                }
                val availableWorkerCount = (playerWorkerCount - assignedWorkerCount).coerceAtLeast(0)
                val workerStatus = if (playerWorkerCount > 0) {
                    " • العمال: $availableWorkerCount متاح / $assignedWorkerCount يعمل"
                } else {
                    ""
                }
                val workerJobs = root.optJSONArray("worker_production_jobs")
                var runningWorkerJobs = 0
                var readyWorkerJobs = 0
                var nearestWorkerSeconds: Long? = null
                if (workerJobs != null) {
                    for (index in 0 until workerJobs.length()) {
                        val job = workerJobs.optJSONObject(index) ?: continue
                        if (job.optBoolean("ready", false)) {
                            readyWorkerJobs++
                        } else {
                            runningWorkerJobs++
                        }
                        val remaining = job.optLong("remaining_seconds")
                        if (remaining > 0L &&
                            (nearestWorkerSeconds == null || remaining < nearestWorkerSeconds!!)
                        ) {
                            nearestWorkerSeconds = remaining
                        }
                    }
                }
                val workerJobStatus = if (runningWorkerJobs + readyWorkerJobs > 0) {
                    val nearest = nearestWorkerSeconds?.let { " • أقرب انتهاء: ${it}ث" } ?: ""
                    " • مهام العمال: $runningWorkerJobs جارية / $readyWorkerJobs جاهزة$nearest"
                } else {
                    ""
                }
                val inventory = root.optJSONObject("inventory")
                val inventoryNames = root.optJSONObject("inventory_item_names")
                val inventoryTypeCount = inventory?.length() ?: 0
                val inventoryPreview = ArrayList<String>(2)
                if (inventory != null) {
                    val keys = inventory.keys()
                    while (keys.hasNext() && inventoryPreview.size < 2) {
                        val itemId = keys.next()
                        val itemName = inventoryNames?.optString(itemId)
                            ?.takeIf { !it.isNullOrBlank() }
                            ?: "عنصر $itemId"
                        inventoryPreview.add("$itemName ×${inventory.optInt(itemId)}")
                    }
                }
                val inventoryStatus = if (inventoryTypeCount > 0) {
                    val preview = inventoryPreview.joinToString("، ")
                    " • المخزون: $inventoryTypeCount أنواع" +
                        if (preview.isNotBlank()) " ($preview)" else ""
                } else {
                    " • المخزون: فارغ"
                }
                val upgradeRecords = root.optJSONArray("upgrade_options")
                val availableUpgrades = if (upgradeRecords == null) 0 else {
                    (0 until upgradeRecords.length()).count { index ->
                        val upgrade = upgradeRecords.optJSONObject(index)
                        upgrade != null
                            && upgrade.optBoolean("unlocked", false)
                            && upgrade.optBoolean("can_afford", false)
                            && upgrade.optBoolean("has_required_inventory", false)
                            && !upgrade.optBoolean("worker_assigned_to_source", false)
                    }
                }
                val upgradeStatus = if (availableUpgrades > 0) {
                    " • ترقيات جاهزة: $availableUpgrades"
                } else {
                    ""
                }
                val population = root.optJSONObject("population")
                val populationStatus = population?.let {
                    " • السكان: ${it.optLong("used")}/${it.optLong("estimated_capacity")}" +
                        " • متاح: ${it.optLong("estimated_available")}"
                } ?: ""
                val status = "ذهب ${resources.optLong("gold")}  •  نقد ${resources.optLong("cash")}  •  خشب ${resources.optLong("wood")}  •  نفط ${resources.optLong("oil")}  •  فولاذ ${resources.optLong("steel")}  •  خبرة ${root.optLong("experience")}$progression$constructionStatus$collectionStatus$workerStatus$workerJobStatus$inventoryStatus$upgradeStatus$populationStatus"
                if (status != lastResourceStatus) {
                    lastResourceStatus = status
                    onWorldStatus?.invoke(status)
                }
            }
            if (lastSnapshotEmitNanos == 0L || nowNanos - lastSnapshotEmitNanos >= 450_000_000L) {
                lastSnapshotEmitNanos = nowNanos
                onSnapshotUpdated?.invoke(root)
            }
            val constructionRecords = root.optJSONArray("constructing_buildings")
            val constructionById = HashMap<Long, Pair<Long, Long>>()
            if (constructionRecords != null) {
                for (index in 0 until constructionRecords.length()) {
                    val record = constructionRecords.optJSONObject(index) ?: continue
                    val instanceId = record.optLong("instance_id", -1L)
                    val remaining = record.optLong("remaining_seconds", -1L)
                    val total = record.optLong("total_seconds", -1L)
                    if (instanceId > 0L && remaining > 0L && total > 0L) {
                        constructionById[instanceId] = remaining to total
                    }
                }
            }
            val records = root.getJSONArray("items")
            val updated = ArrayList<NativeSceneSprite>(records.length())
            for (index in 0 until records.length()) {
                val item = records.getJSONObject(index)
                val instanceId = item.getLong("instance_id")
                val construction = constructionById[instanceId]
                updated.add(
                    NativeSceneSprite(
                        instanceId = instanceId,
                        owner = item.optInt("owner", -1),
                        spriteKey = item.getString("sprite_key"),
                        worldX = item.getDouble("world_x").toFloat(),
                        worldY = item.getDouble("world_y").toFloat(),
                        footprintWidth = item.optInt("footprint_width", 1).coerceAtLeast(1),
                        footprintHeight = item.optInt("footprint_height", 1).coerceAtLeast(1),
                        layer = item.optInt("layer", 0),
                        animation = item.optString("animation", "idle"),
                        health = item.optLong("health", 0L),
                        maxHealth = item.optLong("max_health", 0L),
                        domain = item.optInt("domain", 0),
                        constructionRemainingSeconds = construction?.first,
                        constructionTotalSeconds = construction?.second
                    )
                )
            }
            val orderedItems = updated.sortedWith(
                compareBy<NativeSceneSprite> { it.worldX + it.worldY }
                    .thenBy { it.worldY }
                    .thenBy { it.layer }
                    .thenBy { it.instanceId }
            )
            queueCombatEffects(root, orderedItems, nowNanos)
            nativeSceneSprites = orderedItems
        } catch (_: Exception) {
            // Retain the last fully parsed snapshot; never clear the scene on partial JSON.
        }
    }

    private fun queueCombatEffects(
        snapshot: org.json.JSONObject,
        sceneItems: List<NativeSceneSprite>,
        nowNanos: Long
    ) {
        val events = snapshot.optJSONArray("combat_events") ?: return
        if (events.length() == 0) return
        val itemsById = sceneItems.associateBy { it.instanceId }

        for (index in 0 until events.length()) {
            val event = events.optJSONObject(index) ?: continue
            val tick = event.optLong("tick", -1L)
            val attackerId = event.optLong("attacker_id", -1L)
            val targetId = event.optLong("target_id", -1L)
            if (tick < 0L || attackerId <= 0L || targetId <= 0L) continue

            val eventKey = "$tick:$attackerId:$targetId"
            if (!processedCombatEvents.add(eventKey)) continue
            while (processedCombatEvents.size > 128) {
                val first = processedCombatEvents.firstOrNull() ?: break
                processedCombatEvents.remove(first)
            }

            val attackerSprite = itemsById[attackerId]
            val targetSprite = itemsById[targetId]
            val attackerKey = attackerSprite?.spriteKey.orEmpty().lowercase()
            val attackerIsBuilding = event.optBoolean("attacker_is_building", false)
            val destroyed = event.optBoolean("target_destroyed", false)
            val targetIsUnit = targetSprite != null && (targetSprite.layer == 1 || targetSprite.layer == 2)
            val effectKey = when {
                destroyed && targetIsUnit -> "fx/b.plasmaExplosion.swf"
                destroyed -> "fx/b.fireExplosion.swf"
                attackerIsBuilding -> "fx/b.laserBlue.swf"
                attackerKey.contains("dragon") -> "fx/p.dragonFireBall.swf"
                attackerKey.contains("laser") || attackerKey.contains("gundam") -> "fx/p.laserBeam.swf"
                attackerKey.contains("1245_reptile_gun") -> "fx/b.nuclear.swf"
                attackerKey.contains("1002_red_tank") || attackerKey.contains("tank") -> "fx/p.tankMissile.swf"
                attackerKey.contains("1006_red_bazooka_jeep") -> "fx/b.missile.swf"
                attackerKey.contains("1008_bazooka") -> "fx/b.bazooka.swf"
                attackerKey.contains("1007_soldier") -> "fx/p.bulletRifle.swf"
                attackerKey.contains("1015_aircraft") || attackerSprite?.domain == 1 -> "fx/p.bulletAir.swf"
                attackerKey.contains("1010_apc") -> "fx/p.bulletBig.swf"
                attackerKey.contains("1287_avenger_mech") || attackerKey.contains("mech") -> "fx/p.blueLaserShot.swf"
                attackerKey.contains("tesla") || attackerKey.contains("electric") -> "fx/p.lightningBlue.swf"
                attackerKey.contains("sword") || attackerKey.contains("knight") -> "fx/p.energyBall.swf"
                else -> "fx/p.bullet.swf"
            }
            val soundName = when {
                destroyed && targetSprite?.domain == 1 -> "105_dragondeath.mp3"
                destroyed && targetIsUnit -> "108_die-M.mp3"
                destroyed -> "destroy_building.mp3"
                attackerIsBuilding -> "misil.mp3"
                attackerKey.contains("dragon") -> "104_dragonMove.mp3"
                attackerKey.contains("1245_reptile_gun") -> "explo1.mp3"
                attackerKey.contains("1002_red_tank") || attackerKey.contains("1006_red_bazooka_jeep") -> "misil.mp3"
                attackerKey.contains("1008_bazooka") -> "antitank.mp3"
                attackerKey.contains("1015_aircraft") || attackerSprite?.domain == 1 -> "119_jetmove.mp3"
                attackerKey.contains("1287_avenger_mech") || attackerKey.contains("mech") -> "106_powerLaser.mp3"
                attackerKey.contains("laser") -> "107_laser4.mp3"
                attackerKey.contains("sword") || attackerKey.contains("knight") -> "126_sword2.mp3"
                attackerKey.contains("1007_soldier") -> "gunloop_1.mp3"
                else -> "RobotShot1.mp3"
            }
            onCombatSound?.invoke(soundName)

            val targetX = event.optInt("target_x", 0).toFloat()
            val targetY = event.optInt("target_y", 0).toFloat()
            val targetWidth = event.optInt("target_width", 1).coerceAtLeast(1).toFloat()
            val targetHeight = event.optInt("target_height", 1).coerceAtLeast(1).toFloat()
            val effectAsset = runtimeSpriteAssetsByKey[effectKey] ?: continue
            val duration = effectAsset.timelinePlayer?.playbackDurationNanos
                ?: 900_000_000L

            val impactX = targetX + targetWidth * 0.5f
            val impactY = targetY + targetHeight * 0.5f
            activeCombatEffects.add(
                ActiveCombatEffect(
                    spriteKey = effectKey,
                    worldX = impactX,
                    worldY = impactY,
                    startNanos = nowNanos,
                    durationNanos = duration
                )
            )
            if (destroyed) {
                runtimeSpriteAssetsByKey["fx/b.smokeSmall.swf"]?.let { smokeAsset ->
                    activeCombatEffects.add(
                        ActiveCombatEffect(
                            spriteKey = smokeAsset.source.spriteKey,
                            worldX = impactX,
                            worldY = impactY,
                            startNanos = nowNanos + 120_000_000L,
                            durationNanos = smokeAsset.timelinePlayer?.playbackDurationNanos
                                ?: 900_000_000L
                        )
                    )
                }
            }
            while (activeCombatEffects.size > 16) {
                activeCombatEffects.removeAt(0)
            }
        }
    }

    private fun loadRuntimeSpriteCatalog(): Boolean {
        val spriteCatalog = NativeSpriteCatalog.load(context.assets) ?: return false
        val fxCatalog = NativeSpriteCatalog.load(
            context.assets,
            "socialwars/fx_catalog/catalog.json",
            expectedSpritePrefix = "fx"
        )
        val allSources = (
            spriteCatalog.sources.values + fxCatalog?.sources?.values.orEmpty()
        ).take(MAX_RUNTIME_ASSETS)
        val loadedAssets = ArrayList<RuntimeSpriteAsset>()
        var totalSpritePixels = 0L
        var totalFxPixels = 0L
        var totalSpriteVectorPixels = 0L
        var totalFxVectorPixels = 0L
        var totalSpriteVectorShapes = 0
        var totalFxVectorShapes = 0

        for (source in allSources) {
            val isFx = source.spriteKey.startsWith("fx/")
            val usedAtlasPixels = if (isFx) totalFxPixels else totalSpritePixels
            val maxAtlasPixels = if (isFx) MAX_RUNTIME_FX_ATLAS_PIXELS
                else MAX_RUNTIME_SPRITE_ATLAS_PIXELS
            val remainingAtlasPixels = (maxAtlasPixels - usedAtlasPixels).coerceAtLeast(0L)
            if (remainingAtlasPixels == 0L) continue
            val atlas = NativeAssetLoader.load(
                context.assets, source.bitmapManifestPath, remainingAtlasPixels
            ) ?: continue
            val pagePixels = atlas.pages.sumOf { it.width.toLong() * it.height.toLong() }
            if (usedAtlasPixels + pagePixels > maxAtlasPixels) {
                atlas.pages.forEach { if (!it.isRecycled) it.recycle() }
                continue
            }

            val textures = IntArray(atlas.pages.size)
            GLES20.glGenTextures(textures.size, textures, 0)
            if (textures.any { it == 0 }) {
                if (textures.any { it != 0 }) GLES20.glDeleteTextures(textures.size, textures, 0)
                atlas.pages.forEach { if (!it.isRecycled) it.recycle() }
                continue
            }

            var uploaded = true
            try {
                for (pageIndex in atlas.pages.indices) {
                    val bitmap = atlas.pages[pageIndex]
                    GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[pageIndex])
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
                    android.opengl.GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, bitmap, 0)
                    if (GLES20.glGetError() != GLES20.GL_NO_ERROR) {
                        uploaded = false
                        break
                    }
                }
            } catch (_: Exception) {
                uploaded = false
            } finally {
                GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
            }

            if (!uploaded) {
                GLES20.glDeleteTextures(textures.size, textures, 0)
                atlas.pages.forEach { if (!it.isRecycled) it.recycle() }
                continue
            }

            val timeline = NativeTimelinePlayer.load(
                context.assets, source.timelineManifestPath
            )
            if (atlas.sourceSha256 != source.sourceSha256 ||
                timeline == null ||
                timeline.sourceSha256 != source.sourceSha256
            ) {
                GLES20.glDeleteTextures(textures.size, textures, 0)
                atlas.pages.forEach { if (!it.isRecycled) it.recycle() }
                continue
            }

            val usedVectorPixels = if (isFx) totalFxVectorPixels else totalSpriteVectorPixels
            val maxVectorPixels = if (isFx) MAX_RUNTIME_FX_VECTOR_PIXELS
                else MAX_RUNTIME_VECTOR_PIXELS
            val usedVectorShapes = if (isFx) totalFxVectorShapes else totalSpriteVectorShapes
            val maxVectorShapes = if (isFx) MAX_RUNTIME_FX_VECTOR_SHAPES
                else MAX_RUNTIME_VECTOR_SHAPES
            val pendingShapes = try {
                NativeVectorShapeLoader.load(
                    context.assets,
                    source.shapeManifestPath,
                    source.sourceSha256,
                    (maxVectorPixels - usedVectorPixels).coerceAtLeast(0L),
                    maxVectorShapes - usedVectorShapes,
                    atlas.pages,
                    atlas.regions
                )
            } catch (_: Exception) {
                emptyList()
            } finally {
                atlas.pages.forEach { if (!it.isRecycled) it.recycle() }
            }
            val shapesById = LinkedHashMap<Int, RuntimeVectorShape>()
            for (pendingShape in pendingShapes) {
                val bitmap = pendingShape.bitmap
                val bitmapWidth = bitmap.width
                val bitmapHeight = bitmap.height
                val texture = IntArray(1)
                GLES20.glGenTextures(1, texture, 0)
                if (texture[0] == 0) {
                    if (!bitmap.isRecycled) bitmap.recycle()
                    continue
                }
                var shapeUploaded = false
                try {
                    GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, texture[0])
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
                    GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
                    android.opengl.GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, bitmap, 0)
                    shapeUploaded = GLES20.glGetError() == GLES20.GL_NO_ERROR
                } catch (_: Exception) {
                    shapeUploaded = false
                } finally {
                    GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
                    if (!bitmap.isRecycled) bitmap.recycle()
                }
                if (!shapeUploaded) {
                    GLES20.glDeleteTextures(1, texture, 0)
                    continue
                }
                var endTextureId = 0
                val endBitmap = pendingShape.endBitmap
                if (endBitmap != null) {
                    val endTex = IntArray(1)
                    GLES20.glGenTextures(1, endTex, 0)
                    if (endTex[0] != 0) {
                        var endUploaded = false
                        try {
                            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, endTex[0])
                            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
                            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
                            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
                            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
                            android.opengl.GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, endBitmap, 0)
                            endUploaded = GLES20.glGetError() == GLES20.GL_NO_ERROR
                        } catch (_: Exception) {
                            endUploaded = false
                        } finally {
                            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
                            if (!endBitmap.isRecycled) endBitmap.recycle()
                        }
                        if (endUploaded) {
                            endTextureId = endTex[0]
                        } else {
                            GLES20.glDeleteTextures(1, endTex, 0)
                        }
                    } else if (!endBitmap.isRecycled) {
                        endBitmap.recycle()
                    }
                }
                shapesById[pendingShape.characterId] = RuntimeVectorShape(
                    textureId = texture[0],
                    width = bitmapWidth,
                    height = bitmapHeight,
                    xminTwips = pendingShape.xminTwips,
                    yminTwips = pendingShape.yminTwips,
                    xmaxTwips = pendingShape.xmaxTwips,
                    ymaxTwips = pendingShape.ymaxTwips,
                    endTextureId = endTextureId,
                    endXminTwips = pendingShape.endXminTwips,
                    endYminTwips = pendingShape.endYminTwips,
                    endXmaxTwips = pendingShape.endXmaxTwips,
                    endYmaxTwips = pendingShape.endYmaxTwips
                )
                val vectorPixels = bitmapWidth.toLong() * bitmapHeight.toLong()
                if (isFx) {
                    totalFxVectorPixels += vectorPixels
                    totalFxVectorShapes++
                } else {
                    totalSpriteVectorPixels += vectorPixels
                    totalSpriteVectorShapes++
                }
            }

            loadedAssets.add(
                RuntimeSpriteAsset(
                    source = source,
                    textureIds = textures,
                    regionsById = atlas.regions,
                    shapesById = shapesById,
                    timelinePlayer = timeline,
                    startNanos = System.nanoTime()
                )
            )
            if (isFx) totalFxPixels += pagePixels else totalSpritePixels += pagePixels
        }

        runtimeSpriteAssets = loadedAssets
        runtimeSpriteAssetsByKey = loadedAssets.associateBy { it.source.spriteKey }
        return runtimeSpriteAssets.isNotEmpty()
    }

    private fun loadTextureAtlas() {
        val loaded = NativeAssetLoader.load(context.assets) ?: return
        val generated = IntArray(loaded.pages.size)
        GLES20.glGenTextures(generated.size, generated, 0)
        for (i in loaded.pages.indices) {
            val bitmap = loaded.pages[i]
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, generated[i])
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
            android.opengl.GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, bitmap, 0)
            bitmap.recycle()
        }
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
        atlasTextures = generated
        atlasRegions = loaded.regions.values.sortedBy { it.characterId }
        atlasRegionsById = loaded.regions
    }

    /**
     * Preserve display-list order while merging adjacent sprites that share a texture page
     * and SWF color transform. This cuts GL state changes/draw calls without reordering
     * overlapping objects across atlas pages.
     */
    private fun drawTimelineBatch(
        instances: List<TimelineBitmapInstance>,
        worldX: Float,
        worldY: Float,
        textures: IntArray,
        regions: Map<Int, AtlasSpriteRegion>,
        shapes: Map<Int, RuntimeVectorShape>
    ) {
        if (instances.isEmpty() || (textures.isEmpty() && shapes.isEmpty())) return
        val anchor = timelineBatchAnchorPoint
        if (!projectInto(worldX, worldY, anchor)) return
        val scale = zoom.coerceIn(0.55f, 2.5f) * 0.42
        val pending = timelineBatchGeometry
        pending.clear()
        var pendingPageIndex = -1
        var pendingMr = 0
        var pendingMg = 0
        var pendingMb = 0
        var pendingMa = 0
        var pendingAr = 0
        var pendingAg = 0
        var pendingAb = 0
        var pendingAa = 0

        var pendingBlendMode = 0
        var pendingClipRect: FloatArray? = null

        fun applyClipAndBlend(blendMode: Int, clipRectTwips: FloatArray?) {
            if (blendMode == 8 || blendMode == 9) { // Add / Subtract additive highlight
                GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE)
            } else {
                GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            }
            if (clipRectTwips != null) {
                val rawMinX = ((anchor[0] + (clipRectTwips[0] / 20.0 * scale * 2.0 / width).toFloat()) + 1f) * 0.5f * width
                val rawMaxX = ((anchor[0] + (clipRectTwips[2] / 20.0 * scale * 2.0 / width).toFloat()) + 1f) * 0.5f * width
                val rawBottomY = ((anchor[1] - (clipRectTwips[3] / 20.0 * scale * 2.0 / height).toFloat()) + 1f) * 0.5f * height
                val rawTopY = ((anchor[1] - (clipRectTwips[1] / 20.0 * scale * 2.0 / height).toFloat()) + 1f) * 0.5f * height
                val sx = rawMinX.roundToInt().coerceIn(0, width)
                val sy = rawBottomY.roundToInt().coerceIn(0, height)
                val ex = rawMaxX.roundToInt().coerceIn(sx, width)
                val ey = rawTopY.roundToInt().coerceIn(sy, height)
                GLES20.glEnable(GLES20.GL_SCISSOR_TEST)
                GLES20.glScissor(sx, sy, (ex - sx).coerceAtLeast(0), (ey - sy).coerceAtLeast(0))
            } else {
                GLES20.glDisable(GLES20.GL_SCISSOR_TEST)
            }
        }

        fun flushBatch() {
            val pageIndex = pendingPageIndex
            if (pageIndex < 0) return
            if (pending.size == 0) {
                pendingPageIndex = -1
                return
            }
            if (pageIndex !in textures.indices) {
                pending.clear()
                pendingPageIndex = -1
                return
            }
            applyClipAndBlend(pendingBlendMode, pendingClipRect)
            pending.writeInterleaved(timelineBatchBuffer)
            val buffer = timelineBatchBuffer
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[pageIndex])
            GLES20.glUniform4f(
                textureColorMultiplyHandle, Float.fromBits(pendingMr), Float.fromBits(pendingMg),
                Float.fromBits(pendingMb), Float.fromBits(pendingMa)
            )
            GLES20.glUniform4f(
                textureColorAddHandle, Float.fromBits(pendingAr), Float.fromBits(pendingAg),
                Float.fromBits(pendingAb), Float.fromBits(pendingAa)
            )
            buffer.position(0)
            GLES20.glVertexAttribPointer(texturePositionHandle, 2, GLES20.GL_FLOAT, false, 16, buffer)
            buffer.position(2)
            GLES20.glVertexAttribPointer(textureCoordHandle, 2, GLES20.GL_FLOAT, false, 16, buffer)
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, pending.size / 4)
            pending.clear()
            pendingPageIndex = -1
        }

        GLES20.glUseProgram(textureProgram)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glUniform1i(textureSamplerHandle, 0)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        GLES20.glEnableVertexAttribArray(texturePositionHandle)
        GLES20.glEnableVertexAttribArray(textureCoordHandle)

        for (instanceIndex in 0 until min(instances.size, MAX_TIMELINE_SPRITES)) {
            val instance = instances[instanceIndex]
            val region = regions[instance.characterId]
            if (region == null) {
                val vectorShape = shapes[instance.characterId] ?: continue
                flushBatch()
                applyClipAndBlend(instance.blendMode, instance.clipRectTwips)
                drawVectorShapeInstance(instance, worldX, worldY, vectorShape)
                continue
            }
            if (region.pageIndex !in textures.indices) continue
            val colorTransform = instance.colorTransform
            val pageIndex = region.pageIndex
            val mr = colorTransform.multiply[0].toBits()
            val mg = colorTransform.multiply[1].toBits()
            val mb = colorTransform.multiply[2].toBits()
            val ma = colorTransform.multiply[3].toBits()
            val ar = colorTransform.add[0].toBits()
            val ag = colorTransform.add[1].toBits()
            val ab = colorTransform.add[2].toBits()
            val aa = colorTransform.add[3].toBits()
            val pClip = pendingClipRect
            val iClip = instance.clipRectTwips
            val clipChanged = when {
                pClip === iClip -> false
                pClip == null || iClip == null -> true
                else -> !pClip.contentEquals(iClip)
            }
            if (pendingPageIndex >= 0 && (
                pendingPageIndex != pageIndex ||
                    pendingBlendMode != instance.blendMode ||
                    clipChanged ||
                    pendingMr != mr || pendingMg != mg ||
                    pendingMb != mb || pendingMa != ma ||
                    pendingAr != ar || pendingAg != ag ||
                    pendingAb != ab || pendingAa != aa
            )) {
                flushBatch()
            }
            if (pendingPageIndex < 0) {
                pendingPageIndex = pageIndex
                pendingBlendMode = instance.blendMode
                pendingClipRect = instance.clipRectTwips
                pendingMr = mr
                pendingMg = mg
                pendingMb = mb
                pendingMa = ma
                pendingAr = ar
                pendingAg = ag
                pendingAb = ab
                pendingAa = aa
            }

            val transform = instance.transform
            val twipWidth = region.width * 20.0
            val twipHeight = region.height * 20.0
            val x0 = transform.tx
            val y0 = transform.ty
            val x1 = transform.a * twipWidth + transform.tx
            val y1 = transform.b * twipWidth + transform.ty
            val x2 = transform.a * twipWidth + transform.c * twipHeight + transform.tx
            val y2 = transform.b * twipWidth + transform.d * twipHeight + transform.ty
            val x3 = transform.c * twipHeight + transform.tx
            val y3 = transform.d * twipHeight + transform.ty
            val p0x = anchor[0] + (x0 / 20.0 * scale * 2.0 / width).toFloat()
            val p0y = anchor[1] - (y0 / 20.0 * scale * 2.0 / height).toFloat()
            val p1x = anchor[0] + (x1 / 20.0 * scale * 2.0 / width).toFloat()
            val p1y = anchor[1] - (y1 / 20.0 * scale * 2.0 / height).toFloat()
            val p2x = anchor[0] + (x2 / 20.0 * scale * 2.0 / width).toFloat()
            val p2y = anchor[1] - (y2 / 20.0 * scale * 2.0 / height).toFloat()
            val p3x = anchor[0] + (x3 / 20.0 * scale * 2.0 / width).toFloat()
            val p3y = anchor[1] - (y3 / 20.0 * scale * 2.0 / height).toFloat()
            val u0 = region.x.toFloat() / region.pageWidth
            val v0 = region.y.toFloat() / region.pageHeight
            val u1 = (region.x + region.width).toFloat() / region.pageWidth
            val v1 = (region.y + region.height).toFloat() / region.pageHeight

            // Emit the two triangles directly; avoid allocating corner/position arrays per sprite.
            pending.add(p0x); pending.add(p0y); pending.add(u0); pending.add(v0)
            pending.add(p3x); pending.add(p3y); pending.add(u0); pending.add(v1)
            pending.add(p2x); pending.add(p2y); pending.add(u1); pending.add(v1)
            pending.add(p0x); pending.add(p0y); pending.add(u0); pending.add(v0)
            pending.add(p2x); pending.add(p2y); pending.add(u1); pending.add(v1)
            pending.add(p1x); pending.add(p1y); pending.add(u1); pending.add(v0)
        }
        flushBatch()
        GLES20.glDisable(GLES20.GL_SCISSOR_TEST)
        GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        GLES20.glDisableVertexAttribArray(texturePositionHandle)
        GLES20.glDisableVertexAttribArray(textureCoordHandle)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
        GLES20.glDisable(GLES20.GL_BLEND)
    }


    private fun drawVectorShapeInstance(
        instance: TimelineBitmapInstance,
        worldX: Float,
        worldY: Float,
        shape: RuntimeVectorShape
    ) {
        if (shape.textureId == 0) return
        val hasMorphEnd = shape.endTextureId != 0
        val ratio = if (hasMorphEnd) {
            instance.ratio.coerceIn(0, 65535) / 65535.0
        } else {
            0.0
        }
        // The extractor currently supplies bounded raster endpoints, not paired
        // vertex streams. Interpolate the bounds and cross-fade both endpoint
        // rasters so intermediate PlaceObject ratios do not snap at 50%.
        fun interpolate(start: Int, end: Int): Double =
            start + (end - start) * ratio

        val left = interpolate(shape.xminTwips, if (hasMorphEnd) shape.endXminTwips else shape.xminTwips)
        val right = interpolate(shape.xmaxTwips, if (hasMorphEnd) shape.endXmaxTwips else shape.xmaxTwips)
        val top = interpolate(shape.yminTwips, if (hasMorphEnd) shape.endYminTwips else shape.yminTwips)
        val bottom = interpolate(shape.ymaxTwips, if (hasMorphEnd) shape.endYmaxTwips else shape.ymaxTwips)
        val anchor = vectorShapeAnchorPoint
        if (!projectInto(worldX, worldY, anchor)) return
        val scale = zoom.coerceIn(0.55f, 2.5f) * 0.42
        val transform = instance.transform
        val x0 = transform.a * left + transform.c * top + transform.tx
        val y0 = transform.b * left + transform.d * top + transform.ty
        val x1 = transform.a * right + transform.c * top + transform.tx
        val y1 = transform.b * right + transform.d * top + transform.ty
        val x2 = transform.a * right + transform.c * bottom + transform.tx
        val y2 = transform.b * right + transform.d * bottom + transform.ty
        val x3 = transform.a * left + transform.c * bottom + transform.tx
        val y3 = transform.b * left + transform.d * bottom + transform.ty
        val p0x = anchor[0] + (x0 / 20.0 * scale * 2.0 / width).toFloat()
        val p0y = anchor[1] - (y0 / 20.0 * scale * 2.0 / height).toFloat()
        val p1x = anchor[0] + (x1 / 20.0 * scale * 2.0 / width).toFloat()
        val p1y = anchor[1] - (y1 / 20.0 * scale * 2.0 / height).toFloat()
        val p2x = anchor[0] + (x2 / 20.0 * scale * 2.0 / width).toFloat()
        val p2y = anchor[1] - (y2 / 20.0 * scale * 2.0 / height).toFloat()
        val p3x = anchor[0] + (x3 / 20.0 * scale * 2.0 / width).toFloat()
        val p3y = anchor[1] - (y3 / 20.0 * scale * 2.0 / height).toFloat()
        val vertices = timelineBatchBuffer
        vertices.clear()
        vertices.put(p0x).put(p0y).put(0f).put(0f)
        vertices.put(p3x).put(p3y).put(0f).put(1f)
        vertices.put(p2x).put(p2y).put(1f).put(1f)
        vertices.put(p0x).put(p0y).put(0f).put(0f)
        vertices.put(p2x).put(p2y).put(1f).put(1f)
        vertices.put(p1x).put(p1y).put(1f).put(0f)
        vertices.flip()

        GLES20.glUseProgram(textureProgram)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glUniform1i(textureSamplerHandle, 0)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glEnableVertexAttribArray(texturePositionHandle)
        GLES20.glEnableVertexAttribArray(textureCoordHandle)
        vertices.position(0)
        GLES20.glVertexAttribPointer(texturePositionHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)
        vertices.position(2)
        GLES20.glVertexAttribPointer(textureCoordHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)

        fun drawMorphEndpoint(textureId: Int, opacity: Double) {
            if (textureId == 0 || opacity <= 0.0001) return
            val color = instance.colorTransform
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textureId)
            GLES20.glUniform4f(
                textureColorMultiplyHandle,
                color.multiply[0], color.multiply[1], color.multiply[2],
                (color.multiply[3] * opacity).toFloat()
            )
            GLES20.glUniform4f(
                textureColorAddHandle,
                color.add[0], color.add[1], color.add[2],
                (color.add[3] * opacity).toFloat()
            )
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, 6)
        }

        drawMorphEndpoint(shape.textureId, if (hasMorphEnd) 1.0 - ratio else 1.0)
        if (hasMorphEnd) drawMorphEndpoint(shape.endTextureId, ratio)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
    }

    private fun drawTimelineSprite(
        instance: TimelineBitmapInstance,
        worldX: Float,
        worldY: Float,
        textures: IntArray = atlasTextures,
        regions: Map<Int, AtlasSpriteRegion> = atlasRegionsById
    ) {
        val region = regions[instance.characterId] ?: return
        if (region.pageIndex !in textures.indices) return
        val anchor = timelineSpriteAnchorPoint
        if (!projectInto(worldX, worldY, anchor)) return
        val scale = zoom.coerceIn(0.55f, 2.5f) * 0.42
        val transform = instance.transform
        val twipWidth = region.width * 20.0
        val twipHeight = region.height * 20.0
        val x0 = transform.tx
        val y0 = transform.ty
        val x1 = transform.a * twipWidth + transform.tx
        val y1 = transform.b * twipWidth + transform.ty
        val x2 = transform.a * twipWidth + transform.c * twipHeight + transform.tx
        val y2 = transform.b * twipWidth + transform.d * twipHeight + transform.ty
        val x3 = transform.c * twipHeight + transform.tx
        val y3 = transform.d * twipHeight + transform.ty
        val p0x = anchor[0] + (x0 / 20.0 * scale * 2.0 / width).toFloat()
        val p0y = anchor[1] - (y0 / 20.0 * scale * 2.0 / height).toFloat()
        val p1x = anchor[0] + (x1 / 20.0 * scale * 2.0 / width).toFloat()
        val p1y = anchor[1] - (y1 / 20.0 * scale * 2.0 / height).toFloat()
        val p2x = anchor[0] + (x2 / 20.0 * scale * 2.0 / width).toFloat()
        val p2y = anchor[1] - (y2 / 20.0 * scale * 2.0 / height).toFloat()
        val p3x = anchor[0] + (x3 / 20.0 * scale * 2.0 / width).toFloat()
        val p3y = anchor[1] - (y3 / 20.0 * scale * 2.0 / height).toFloat()
        val u0 = region.x.toFloat() / region.pageWidth
        val v0 = region.y.toFloat() / region.pageHeight
        val u1 = (region.x + region.width).toFloat() / region.pageWidth
        val v1 = (region.y + region.height).toFloat() / region.pageHeight
        val vertices = timelineBatchBuffer
        vertices.clear()
        vertices.put(p0x).put(p0y).put(u0).put(v0)
        vertices.put(p3x).put(p3y).put(u0).put(v1)
        vertices.put(p2x).put(p2y).put(u1).put(v1)
        vertices.put(p0x).put(p0y).put(u0).put(v0)
        vertices.put(p2x).put(p2y).put(u1).put(v1)
        vertices.put(p1x).put(p1y).put(u1).put(v0)
        vertices.flip()
        GLES20.glUseProgram(textureProgram)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[region.pageIndex])
        GLES20.glUniform1i(textureSamplerHandle, 0)
        GLES20.glUniform4fv(textureColorMultiplyHandle, 1, instance.colorTransform.multiply, 0)
        GLES20.glUniform4fv(textureColorAddHandle, 1, instance.colorTransform.add, 0)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        GLES20.glEnableVertexAttribArray(texturePositionHandle)
        GLES20.glEnableVertexAttribArray(textureCoordHandle)
        vertices.position(0)
        GLES20.glVertexAttribPointer(texturePositionHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)
        vertices.position(2)
        GLES20.glVertexAttribPointer(textureCoordHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, 6)
        GLES20.glDisableVertexAttribArray(texturePositionHandle)
        GLES20.glDisableVertexAttribArray(textureCoordHandle)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
        GLES20.glDisable(GLES20.GL_BLEND)
    }

    private fun appendConstructionProgress(
        out: FloatGeometry,
        item: NativeSceneSprite
    ) {
        val remaining = item.constructionRemainingSeconds ?: return
        val total = item.constructionTotalSeconds ?: return
        if (remaining <= 0L || total <= 0L) return
        val left = constructionLeftPoint
        val right = constructionRightPoint
        if (!projectInto(item.worldX, item.worldY + item.footprintHeight.toFloat(), left)
            || !projectInto(
                item.worldX + item.footprintWidth.toFloat(),
                item.worldY + item.footprintHeight.toFloat(),
                right
            )
        ) return
        val barWidth = (right[0] - left[0]) * 0.78f
        if (barWidth <= 0.012f) return
        val barLeft = left[0] + (right[0] - left[0] - barWidth) / 2f
        val barBottom = min(left[1], right[1]) - 0.038f
        val barHeight = 0.012f
        quad(
            out,
            barLeft, barBottom,
            barLeft + barWidth, barBottom,
            barLeft + barWidth, barBottom + barHeight,
            barLeft, barBottom + barHeight,
            constructionBackgroundColor
        )

        val progress = (1.0 - remaining.toDouble() / total.toDouble())
            .toFloat().coerceIn(0f, 1f)
        val fillWidth = barWidth * progress
        if (fillWidth > 0.002f) {
            quad(
                out,
                barLeft, barBottom,
                barLeft + fillWidth, barBottom,
                barLeft + fillWidth, barBottom + barHeight,
                barLeft, barBottom + barHeight,
                constructionProgressColor
            )
        }
    }

    private fun drawSolidGeometry(geometry: FloatGeometry) {
        if (geometry.size == 0) return
        val vertexCount = geometry.size / 6
        val requiredPositions = vertexCount * 2
        val requiredColors = vertexCount * 4
        if (solidPositionBuffer.capacity() < requiredPositions) {
            solidPositionBuffer = emptyFloatBuffer(requiredPositions)
        }
        if (solidColorBuffer.capacity() < requiredColors) {
            solidColorBuffer = emptyFloatBuffer(requiredColors)
        }
        geometry.writeSeparate(solidPositionBuffer, solidColorBuffer)
        GLES20.glUseProgram(program)
        GLES20.glEnableVertexAttribArray(positionHandle)
        GLES20.glEnableVertexAttribArray(colorHandle)
        GLES20.glVertexAttribPointer(positionHandle, 2, GLES20.GL_FLOAT, false, 0, solidPositionBuffer)
        GLES20.glVertexAttribPointer(colorHandle, 4, GLES20.GL_FLOAT, false, 0, solidColorBuffer)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, vertexCount)
        GLES20.glDisableVertexAttribArray(positionHandle)
        GLES20.glDisableVertexAttribArray(colorHandle)
        GLES20.glDisable(GLES20.GL_BLEND)
    }

    private fun drawAtlasSprite(
        region: AtlasSpriteRegion,
        worldX: Float,
        worldY: Float,
        textures: IntArray = atlasTextures,
    ) {
        if (region.pageIndex !in textures.indices) return
        val anchor = atlasSpriteAnchorPoint
        if (!projectInto(worldX, worldY, anchor)) return
        val scale = zoom.coerceIn(0.55f, 2.5f) * 0.42f
        val spriteWidth = (region.width * scale / width * 2f).coerceAtMost(1.5f)
        val spriteHeight = (region.height * scale / height * 2f).coerceAtMost(1.5f)
        val left = anchor[0] - spriteWidth / 2f
        val right = anchor[0] + spriteWidth / 2f
        val bottom = anchor[1]
        val top = bottom + spriteHeight
        val u0 = region.x.toFloat() / region.pageWidth
        val v0 = region.y.toFloat() / region.pageHeight
        val u1 = (region.x + region.width).toFloat() / region.pageWidth
        val v1 = (region.y + region.height).toFloat() / region.pageHeight
        val vertices = timelineBatchBuffer
        vertices.clear()
        vertices.put(left).put(top).put(u0).put(v0)
        vertices.put(left).put(bottom).put(u0).put(v1)
        vertices.put(right).put(bottom).put(u1).put(v1)
        vertices.put(left).put(top).put(u0).put(v0)
        vertices.put(right).put(bottom).put(u1).put(v1)
        vertices.put(right).put(top).put(u1).put(v0)
        vertices.flip()
        GLES20.glUseProgram(textureProgram)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, textures[region.pageIndex])
        GLES20.glUniform1i(textureSamplerHandle, 0)
        GLES20.glUniform4f(textureColorMultiplyHandle, 1f, 1f, 1f, 1f)
        GLES20.glUniform4f(textureColorAddHandle, 0f, 0f, 0f, 0f)
        GLES20.glEnable(GLES20.GL_BLEND)
        GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
        GLES20.glEnableVertexAttribArray(texturePositionHandle)
        GLES20.glEnableVertexAttribArray(textureCoordHandle)
        vertices.position(0)
        GLES20.glVertexAttribPointer(texturePositionHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)
        vertices.position(2)
        GLES20.glVertexAttribPointer(textureCoordHandle, 2, GLES20.GL_FLOAT, false, 16, vertices)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, 6)
        GLES20.glDisableVertexAttribArray(texturePositionHandle)
        GLES20.glDisableVertexAttribArray(textureCoordHandle)
        GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, 0)
        GLES20.glDisable(GLES20.GL_BLEND)
    }

    fun panBy(dx: Float, dy: Float) {
        if (!dx.isFinite() || !dy.isFinite() || (dx == 0f && dy == 0f)) return
        val previousX = centerX
        val previousY = centerY
        centerX -= (dx / tileWidth + dy / tileHeight) / (2f * zoom)
        centerY -= (dy / tileHeight - dx / tileWidth) / (2f * zoom)
        clampCameraCenter()
        if (centerX != previousX || centerY != previousY) gridGeometryDirty = true
    }

    fun zoomBy(factor: Float) {
        zoomAt(factor, width * 0.5f, height * 0.5f)
    }

    fun zoomAt(factor: Float, screenX: Float, screenY: Float) {
        if (!factor.isFinite() || factor <= 0f ||
            !screenX.isFinite() || !screenY.isFinite() ||
            width <= 0 || height <= 0 || zoom <= 0f
        ) return

        val oldIsoX = (screenX - width * 0.5f) / (tileWidth * zoom * 0.5f)
        val oldIsoY = (screenY - height * 0.5f) / (tileHeight * zoom * 0.5f)
        val anchorWorldX = centerX + (oldIsoX + oldIsoY) * 0.5f
        val anchorWorldY = centerY + (oldIsoY - oldIsoX) * 0.5f
        val nextZoom = min(2.5f, max(0.55f, zoom * factor))
        if (nextZoom == zoom) return

        zoom = nextZoom
        val newIsoX = (screenX - width * 0.5f) / (tileWidth * zoom * 0.5f)
        val newIsoY = (screenY - height * 0.5f) / (tileHeight * zoom * 0.5f)
        centerX = anchorWorldX - (newIsoX + newIsoY) * 0.5f
        centerY = anchorWorldY - (newIsoY - newIsoX) * 0.5f
        clampCameraCenter()
        gridGeometryDirty = true
    }

    /** Keep a small portion of the world visible so gestures cannot strand the camera off-map. */
    private fun clampCameraCenter() {
        if (width <= 0 || height <= 0 || zoom <= 0f || !zoom.isFinite()) return
        val visibleHalfExtent = (
            width.toFloat() / (tileWidth * zoom) +
                height.toFloat() / (tileHeight * zoom)
            ) * 0.5f
        val margin = 1.5f
        val minCenterX = margin - visibleHalfExtent
        val maxCenterX = mapWidth.toFloat() - margin + visibleHalfExtent
        val minCenterY = margin - visibleHalfExtent
        val maxCenterY = mapHeight.toFloat() - margin + visibleHalfExtent
        centerX = centerX.coerceIn(minCenterX, maxCenterX)
        centerY = centerY.coerceIn(minCenterY, maxCenterY)
    }

    private fun project(x: Float, y: Float): FloatArray? {
        val point = NativeBridge.project(
            centerX, centerY, zoom, width, height, tileWidth, tileHeight, x, y
        ) ?: return null
        return floatArrayOf(point[0] / width * 2f - 1f, 1f - point[1] / height * 2f)
    }

    private fun projectInto(x: Float, y: Float, destination: FloatArray): Boolean {
        if (!NativeBridge.projectInto(
            centerX, centerY, zoom, width, height, tileWidth, tileHeight,
            x, y, destination
        )) return false
        destination[0] = destination[0] / width * 2f - 1f
        destination[1] = 1f - destination[1] / height * 2f
        return true
    }

    private fun marker(out: FloatGeometry, x: Float, y: Float, r: Float, g: Float, b: Float) {
        val base = project(x, y) ?: return
        val top = project(x, y - 0.65f) ?: return
        val right = project(x + 0.35f, y - 0.3f) ?: return
        val left = project(x - 0.35f, y - 0.3f) ?: return
        val c = floatArrayOf(r, g, b, 1f)
        triangle(out, base, right, top, c)
        triangle(out, top, left, base, c)
    }

    private fun quad(out: FloatGeometry, a: FloatArray, b: FloatArray, c: FloatArray, d: FloatArray, color: FloatArray) {
        triangle(out, a, b, c, color); triangle(out, a, c, d, color)
    }

    private fun quad(
        out: FloatGeometry,
        ax: Float, ay: Float,
        bx: Float, by: Float,
        cx: Float, cy: Float,
        dx: Float, dy: Float,
        color: FloatArray
    ) {
        triangle(out, ax, ay, bx, by, cx, cy, color)
        triangle(out, ax, ay, cx, cy, dx, dy, color)
    }
    private fun line(out: FloatGeometry, a: FloatArray, b: FloatArray, color: FloatArray) {
        val dx = b[0] - a[0]
        val dy = b[1] - a[1]
        val length = kotlin.math.sqrt(dx * dx + dy * dy).coerceAtLeast(0.00001f)
        val ox = -dy / length * 0.0015f
        val oy = dx / length * 0.0015f
        val p0x = a[0] + ox
        val p0y = a[1] + oy
        val p1x = a[0] - ox
        val p1y = a[1] - oy
        val p2x = b[0] - ox
        val p2y = b[1] - oy
        val p3x = b[0] + ox
        val p3y = b[1] + oy
        triangle(out, p0x, p0y, p1x, p1y, p2x, p2y, color)
        triangle(out, p0x, p0y, p2x, p2y, p3x, p3y, color)
    }
    private fun triangle(out: FloatGeometry, a: FloatArray, b: FloatArray, c: FloatArray, color: FloatArray) {
        triangle(out, a[0], a[1], b[0], b[1], c[0], c[1], color)
    }
    private fun triangle(
        out: FloatGeometry,
        ax: Float, ay: Float,
        bx: Float, by: Float,
        cx: Float, cy: Float,
        color: FloatArray
    ) {
        out.add(ax); out.add(ay)
        out.add(color[0]); out.add(color[1]); out.add(color[2]); out.add(color[3])
        out.add(bx); out.add(by)
        out.add(color[0]); out.add(color[1]); out.add(color[2]); out.add(color[3])
        out.add(cx); out.add(cy)
        out.add(color[0]); out.add(color[1]); out.add(color[2]); out.add(color[3])
    }
    private fun compile(type: Int, source: String): Int {
        val shader = GLES20.glCreateShader(type)
        GLES20.glShaderSource(shader, source)
        GLES20.glCompileShader(shader)
        val status = IntArray(1)
        GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, status, 0)
        check(status[0] == GLES20.GL_TRUE) { GLES20.glGetShaderInfoLog(shader) }
        return shader
    }
    private fun emptyFloatBuffer(capacityFloats: Int): FloatBuffer =
        ByteBuffer.allocateDirect(capacityFloats.coerceAtLeast(1) * 4)
            .order(ByteOrder.nativeOrder()).asFloatBuffer()

    private fun ensureWorldBuffers(vertexCount: Int) {
        val requiredPositions = vertexCount * 2
        val requiredColors = vertexCount * 4
        if (worldPositionBuffer.capacity() < requiredPositions) {
            worldPositionBuffer = emptyFloatBuffer(requiredPositions)
        }
        if (worldColorBuffer.capacity() < requiredColors) {
            worldColorBuffer = emptyFloatBuffer(requiredColors)
        }
    }

    /** Primitive float accumulator with reusable position/color output buffers. */
    private class FloatGeometry(initialCapacity: Int) {
        private var values = FloatArray(initialCapacity.coerceAtLeast(16))
        var size: Int = 0
            private set

        fun add(value: Float) {
            if (size == values.size) {
                values = values.copyOf((values.size * 2).coerceAtLeast(32))
            }
            values[size++] = value
        }

        fun clear() { size = 0 }

        fun writeSeparate(positions: FloatBuffer, colors: FloatBuffer) {
            positions.clear()
            colors.clear()
            var index = 0
            while (index < size) {
                positions.put(values[index++])
                positions.put(values[index++])
                colors.put(values[index++])
                colors.put(values[index++])
                colors.put(values[index++])
                colors.put(values[index++])
            }
            positions.flip()
            colors.flip()
        }

        fun writeInterleaved(buffer: FloatBuffer) {
            check(buffer.capacity() >= size) { "Timeline batch exceeds its reusable GPU buffer" }
            buffer.clear()
            buffer.put(values, 0, size)
            buffer.flip()
        }
    }

}
