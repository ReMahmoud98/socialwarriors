package com.socialwars.nativehost

import android.content.Context
import android.opengl.GLSurfaceView
import android.view.MotionEvent
import android.view.ViewConfiguration
import kotlin.math.abs

internal class SocialWarsSurface(
    context: Context,
    initialSession: NativeGameSession
) : GLSurfaceView(context) {
    private var gameSession: NativeGameSession = initialSession
    private val gameRenderer = SocialWarsRenderer(context, initialSession)

    private enum class CommandMode { NONE, MOVE, ATTACK, GROUP_SELECT, GROUP_MOVE, PLACE_BUILDING, COLLECT, WORKER_ASSIGN, UPGRADE_BUILDING, MOVE_BUILDING }
    private var commandMode = CommandMode.NONE
    private var selectedUnitId: Long? = null
    private val selectedGroupUnitIds = LinkedHashSet<Long>()
    private var selectedBuildingDefinitionId: Long? = null
    private var selectedBuildingInstanceId: Long? = null
    private var selectedWorkerProductionOption: Int? = null
    private var previewRotationQuadrants: Int = 0
    var onCommandFeedback: ((String) -> Unit)? = null
    var onWorldStatus: ((String) -> Unit)? = null
    var onCombatSound: ((String) -> Unit)? = null
    var onUnitSelected: ((Long?) -> Unit)? = null
    var onSnapshotUpdated: ((org.json.JSONObject) -> Unit)? = null
    var onPlacementPreviewChanged: ((active: Boolean, x: Int, y: Int, valid: Boolean) -> Unit)? = null

    init {
        gameRenderer.onWorldStatus = { value ->
            post { onWorldStatus?.invoke(value) }
        }
        gameRenderer.onCombatSound = { value ->
            post { onCombatSound?.invoke(value) }
        }
        gameRenderer.onSnapshotUpdated = { snapshot ->
            post { onSnapshotUpdated?.invoke(snapshot) }
        }
        setEGLContextClientVersion(2)
        preserveEGLContextOnPause = true
        setRenderer(gameRenderer)
        renderMode = RENDERMODE_CONTINUOUSLY
    }

    private var lastX = 0f
    private var lastY = 0f
    private var downX = 0f
    private var downY = 0f
    private var lastDistance = 0f
    private var lastFocusX = 0f
    private var lastFocusY = 0f
    private var multiTouchActive = false
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
    private var gestureMoved = false

    private fun discardGroupSelection() {
        if (selectedGroupUnitIds.isEmpty()) return
        selectedGroupUnitIds.clear()
        queueEvent { gameRenderer.setSelectedUnit(null) }
    }

    fun setMoveMode(unitId: Long) {
        discardGroupSelection()
        selectedUnitId = unitId
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.MOVE
        queueEvent { gameRenderer.setSelectedUnit(unitId) }
        onCommandFeedback?.invoke("اضغط على الخلية المطلوبة لتحريك الوحدة")
    }

    fun beginGroupMoveSelection() {
        selectedGroupUnitIds.clear()
        selectedUnitId = null
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.GROUP_SELECT
        queueEvent { gameRenderer.setSelectedUnit(null) }
        onUnitSelected?.invoke(null)
        onCommandFeedback?.invoke("اضغط على وحداتك لإضافتها إلى المجموعة (2 إلى 16 وحدة)")
    }

    fun confirmGroupMoveSelection() {
        if (commandMode != CommandMode.GROUP_SELECT) {
            onCommandFeedback?.invoke("ابدأ أولاً وضع تحديد المجموعة")
            return
        }
        if (selectedGroupUnitIds.size < 2) {
            onCommandFeedback?.invoke("حدد وحدتين على الأقل قبل إصدار أمر الحركة")
            return
        }
        commandMode = CommandMode.GROUP_MOVE
        onCommandFeedback?.invoke("تم تحديد ${selectedGroupUnitIds.size} وحدات؛ اضغط على الوجهة لإصدار أمر واحد للمجموعة")
    }

    fun setAttackMode(unitId: Long) {
        discardGroupSelection()
        selectedUnitId = unitId
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.ATTACK
        queueEvent { gameRenderer.setSelectedUnit(unitId) }
        onCommandFeedback?.invoke("اضغط بالقرب من المبنى المراد مهاجمته")
    }

    fun setWorkerProductionMode(workerId: Long, optionIndex: Int) {
        discardGroupSelection()
        selectedUnitId = workerId
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = optionIndex
        commandMode = CommandMode.WORKER_ASSIGN
        queueEvent { gameRenderer.setSelectedUnit(workerId) }
        onCommandFeedback?.invoke("اضغط على مصنع الموارد لإسناد العامل")
    }

    @Synchronized
    fun claimWorkerProduction(workerId: Long) {
        try {
            val result = gameSession.claimWorkerProduction(workerId)
            onCommandFeedback?.invoke(
                "تم استلام +${result.amount} ${result.resource} من الإنتاج"
            )
        } catch (error: Exception) {
            onCommandFeedback?.invoke(error.message ?: "تعذر استلام إنتاج العامل")
        }
    }

    fun setUpgradeMode() {
        discardGroupSelection()
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.UPGRADE_BUILDING
        onCommandFeedback?.invoke("اضغط على مبنى لعرض الترقية وتنفيذها")
    }

    fun setCollectMode() {
        discardGroupSelection()
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.COLLECT
        onCommandFeedback?.invoke("اضغط على مبنى منتج لتحصيل موارده")
    }

    fun setBuildingMoveMode() {
        discardGroupSelection()
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        commandMode = CommandMode.MOVE_BUILDING
        onCommandFeedback?.invoke("اضغط على المبنى المراد نقله، ثم اختر موقعه الجديد")
    }

    fun setPlaceBuildingMode(definitionId: Long): Boolean {
        discardGroupSelection()
        selectedWorkerProductionOption = null
        if (!gameSession.canBuildBuilding(definitionId)) {
            selectedBuildingDefinitionId = null
            selectedBuildingInstanceId = null
            commandMode = CommandMode.NONE
            onCommandFeedback?.invoke("هذا المبنى غير متاح في مستواك الحالي")
            return false
        }
        selectedBuildingDefinitionId = definitionId
        previewRotationQuadrants = 0
        commandMode = CommandMode.PLACE_BUILDING
        queueEvent { gameRenderer.clearPlacementPreview() }
        onPlacementPreviewChanged?.invoke(true, 0, 0, false)
        onCommandFeedback?.invoke("اضغط على الخريطة لمعاينة مكان البناء")
        return true
    }

    fun rotatePendingPlacement() {
        val defId = selectedBuildingDefinitionId ?: return
        if (commandMode != CommandMode.PLACE_BUILDING) return
        previewRotationQuadrants = (previewRotationQuadrants + 1) % 4
        queueEvent {
            val preview = gameRenderer.rotatePlacementPreview(defId, previewRotationQuadrants)
            post {
                if (preview != null) {
                    onPlacementPreviewChanged?.invoke(true, preview.first, preview.second, preview.third)
                    onCommandFeedback?.invoke(
                        if (preview.third) "اتجاه البناء مناسب (${preview.first}, ${preview.second})"
                        else "الموقع غير صالح بعد التدوير"
                    )
                }
            }
        }
    }

    fun confirmPendingPlacement() {
        val defId = selectedBuildingDefinitionId ?: return
        if (commandMode != CommandMode.PLACE_BUILDING) return
        val rot = previewRotationQuadrants
        queueEvent {
            val result = gameRenderer.confirmPlacementPreview(defId, rot)
            post {
                onCommandFeedback?.invoke(result)
                if (result.startsWith("تم وضع المبنى")) {
                    commandMode = CommandMode.NONE
                    selectedBuildingDefinitionId = null
                    onPlacementPreviewChanged?.invoke(false, 0, 0, false)
                }
            }
        }
    }

    fun cancelCommandMode() {
        commandMode = CommandMode.NONE
        selectedUnitId = null
        selectedGroupUnitIds.clear()
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        previewRotationQuadrants = 0
        queueEvent {
            gameRenderer.setSelectedUnit(null)
            gameRenderer.clearPlacementPreview()
        }
        onUnitSelected?.invoke(null)
        onPlacementPreviewChanged?.invoke(false, 0, 0, false)
        onCommandFeedback?.invoke("تم إلغاء الأمر")
    }

    @Synchronized
    fun spawnUnit(definitionId: Long, x: Int, y: Int, owner: Int): Long {
        if (!gameSession.canTrainUnit(definitionId)) {
            selectedBuildingDefinitionId = null
            selectedBuildingInstanceId = null
            commandMode = CommandMode.NONE
            throw NativeGameCommandException(
                "تدريب الوحدة",
                "لا يمكن تدريب هذه الوحدة حالياً؛ افتحها بالمستوى المطلوب وابنِ مبناها التدريبي",
                -21
            )
        }
        return gameSession.trainUnit(definitionId, x, y, owner).also {
            selectedUnitId = it
            commandMode = CommandMode.NONE
            queueEvent { gameRenderer.setSelectedUnit(it) }
        }
    }

    @Synchronized fun collectAllReady(): Int = gameSession.collectAllReady()
    @Synchronized fun buyInventoryItem(itemId: Long, quantity: Int) = gameSession.buyInventoryItem(itemId, quantity)
    @Synchronized fun enqueueTraining(definitionId: Long, x: Int, y: Int, owner: Int = 1): Long =
        gameSession.enqueueTraining(definitionId, x, y, owner)
    @Synchronized fun cancelTraining(queueId: Long) = gameSession.cancelTraining(queueId)
    @Synchronized fun upgradeBuilding(instanceId: Long): Long = gameSession.upgradeBuilding(instanceId)
    @Synchronized fun startResearch(techId: String) = gameSession.startResearch(techId)
    @Synchronized fun cancelResearch() = gameSession.cancelResearch()
    @Synchronized fun startCampaign(stageId: Int) = gameSession.startCampaign(stageId)
    @Synchronized fun finishCampaign(): Boolean = gameSession.finishCampaign()
    @Synchronized fun claimGoal(goalId: Long): Long = gameSession.claimGoal(goalId)
    @Synchronized fun snapshotJson(): String = gameSession.snapshotJson()
    @Synchronized fun catalogJson(): String = gameSession.catalogJson()

    @Synchronized
    fun saveSession(): ByteArray = gameSession.save()

    @Synchronized
    fun replaceSession(next: NativeGameSession) {
        val previous = gameSession
        gameSession = next
        selectedUnitId = null
        selectedGroupUnitIds.clear()
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        previewRotationQuadrants = 0
        commandMode = CommandMode.NONE
        onPlacementPreviewChanged?.invoke(false, 0, 0, false)
        queueEvent {
            gameRenderer.replaceSession(next)
            previous.close()
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastX = event.x
                lastY = event.y
                downX = event.x
                downY = event.y
                lastDistance = 0f
                multiTouchActive = false
                gestureMoved = false
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) {
                    lastDistance = distance(event)
                    lastFocusX = (event.getX(0) + event.getX(1)) * 0.5f
                    lastFocusY = (event.getY(0) + event.getY(1)) * 0.5f
                    multiTouchActive = true
                }
                gestureMoved = true
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount >= 2) {
                    val current = distance(event)
                    val focusX = (event.getX(0) + event.getX(1)) * 0.5f
                    val focusY = (event.getY(0) + event.getY(1)) * 0.5f
                    if (lastDistance > 0f && current > 0f) {
                        val ratio = (current / lastDistance).coerceIn(0.5f, 2f)
                        val anchorX = lastFocusX
                        val anchorY = lastFocusY
                        val panX = focusX - lastFocusX
                        val panY = focusY - lastFocusY
                        queueEvent {
                            if (abs(ratio - 1f) > 0.001f) {
                                gameRenderer.zoomAt(ratio, anchorX, anchorY)
                            }
                            if (abs(panX) > 0.1f || abs(panY) > 0.1f) {
                                gameRenderer.panBy(panX, panY)
                            }
                        }
                    }
                    lastDistance = current
                    lastFocusX = focusX
                    lastFocusY = focusY
                    multiTouchActive = true
                    gestureMoved = true
                } else {
                    val dx = event.x - lastX
                    val dy = event.y - lastY
                    val dragX = event.x - downX
                    val dragY = event.y - downY
                    val crossedTouchSlop = !gestureMoved &&
                        (abs(dragX) > touchSlop || abs(dragY) > touchSlop)
                    if (crossedTouchSlop) {
                        gestureMoved = true
                        queueEvent { gameRenderer.panBy(dragX, dragY) }
                    } else if (gestureMoved && !multiTouchActive) {
                        queueEvent { gameRenderer.panBy(dx, dy) }
                    }
                }
                lastX = event.x
                lastY = event.y
                return true
            }
            MotionEvent.ACTION_UP -> {
                if (!gestureMoved) dispatchCommandTap(event.x, event.y)
                lastDistance = 0f
                multiTouchActive = false
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val remainingIndex = if (event.actionIndex == 0) 1 else 0
                if (remainingIndex < event.pointerCount) {
                    lastX = event.getX(remainingIndex)
                    lastY = event.getY(remainingIndex)
                    downX = lastX
                    downY = lastY
                }
                lastDistance = 0f
                multiTouchActive = false
                gestureMoved = true
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                lastDistance = 0f
                multiTouchActive = false
                gestureMoved = true
                return true
            }
        }
        return true
    }

    private fun dispatchCommandTap(x: Float, y: Float) {
        val mode = commandMode
        val unitId = selectedUnitId
        val buildingId = selectedBuildingDefinitionId
        val productionOptionIndex = selectedWorkerProductionOption
        if (mode == CommandMode.GROUP_SELECT) {
            queueEvent {
                val selected = gameRenderer.selectUnitAt(x, y)
                if (selected != null) gameRenderer.setSelectedUnit(selected)
                post {
                    if (selected == null) {
                        onCommandFeedback?.invoke("اضغط على وحدة من وحداتك لتحديدها")
                    } else {
                        if (selected in selectedGroupUnitIds) {
                            selectedGroupUnitIds.remove(selected)
                        } else if (selectedGroupUnitIds.size < 16) {
                            selectedGroupUnitIds.add(selected)
                        }
                        selectedUnitId = selected
                        val selectedIds = selectedGroupUnitIds.toList()
                        queueEvent { gameRenderer.setSelectedUnits(selectedIds) }
                        onUnitSelected?.invoke(selected)
                        onCommandFeedback?.invoke(
                            "الوحدات المحددة: ${selectedGroupUnitIds.size} / 16 — اضغط تأكيد التحديد عند الانتهاء"
                        )
                    }
                }
            }
            return
        }
        if (mode == CommandMode.GROUP_MOVE) {
            val group = selectedGroupUnitIds.toList()
            commandMode = CommandMode.NONE
            queueEvent {
                val result = gameRenderer.orderGroupMoveAt(x, y, group)
                post {
                    if (result.startsWith("تم إصدار حركة جماعية")) {
                        selectedGroupUnitIds.clear()
                        selectedUnitId = null
                        queueEvent { gameRenderer.setSelectedUnit(null) }
                        onUnitSelected?.invoke(null)
                    } else {
                        commandMode = CommandMode.GROUP_MOVE
                        val selectedIds = selectedGroupUnitIds.toList()
                        queueEvent { gameRenderer.setSelectedUnits(selectedIds) }
                    }
                    onCommandFeedback?.invoke(result)
                }
            }
            return
        }
        if (mode == CommandMode.NONE) {
            queueEvent {
                val selected = gameRenderer.selectUnitAt(x, y)
                gameRenderer.setSelectedUnit(selected)
                post {
                    selectedUnitId = selected
                    onUnitSelected?.invoke(selected)
                    if (selected != null) {
                        onCommandFeedback?.invoke("تم تحديد الوحدة #$selected")
                    }
                }
            }
            return
        }
        if ((mode == CommandMode.MOVE || mode == CommandMode.ATTACK) && unitId == null) return
        if (mode == CommandMode.PLACE_BUILDING) {
            val defId = buildingId ?: return
            val rot = previewRotationQuadrants
            queueEvent {
                val previousCell = gameRenderer.currentPlacementCell()
                val preview = gameRenderer.previewBuildingAt(x, y, defId, rot)
                if (preview != null && previousCell != null &&
                    previousCell.first == preview.first && previousCell.second == preview.second &&
                    preview.third
                ) {
                    val placed = gameRenderer.confirmPlacementPreview(defId, rot)
                    post {
                        onCommandFeedback?.invoke(placed)
                        if (placed.startsWith("تم وضع المبنى")) {
                            commandMode = CommandMode.NONE
                            selectedBuildingDefinitionId = null
                            onPlacementPreviewChanged?.invoke(false, 0, 0, false)
                        }
                    }
                } else {
                    post {
                        if (preview != null) {
                            onPlacementPreviewChanged?.invoke(true, preview.first, preview.second, preview.third)
                            onCommandFeedback?.invoke(
                                if (preview.third) "معاينة صالحة عند ${preview.first}, ${preview.second} — اضغط مجدداً أو زر التأكيد"
                                else "الموقع (${preview.first}, ${preview.second}) مشغول أو خارج الخريطة"
                            )
                        } else {
                            onCommandFeedback?.invoke("اضغط داخل حدود الخريطة")
                        }
                    }
                }
            }
            return
        }
        if (mode == CommandMode.MOVE_BUILDING) {
            val sourceBuildingId = selectedBuildingInstanceId
            if (sourceBuildingId == null) {
                queueEvent {
                    val selected = gameRenderer.buildingInstanceAt(x, y)
                    post {
                        selectedBuildingInstanceId = selected
                        onCommandFeedback?.invoke(
                            if (selected == null) "لم يتم تحديد مبنى؛ اضغط على مبنى واضح أولاً"
                            else "تم تحديد المبنى #$selected؛ اضغط على موقعه الجديد"
                        )
                    }
                }
            } else {
                commandMode = CommandMode.NONE
                selectedBuildingInstanceId = null
                queueEvent {
                    val result = gameRenderer.moveBuildingTo(x, y, sourceBuildingId)
                    post {
                        onCommandFeedback?.invoke(result)
                        if (!result.startsWith("تم نقل المبنى #")) {
                            selectedBuildingInstanceId = sourceBuildingId
                            commandMode = CommandMode.MOVE_BUILDING
                        }
                    }
                }
            }
            return
        }

        if (mode == CommandMode.UPGRADE_BUILDING) {
            commandMode = CommandMode.NONE
            queueEvent {
                val result = gameRenderer.upgradeBuildingAt(x, y)
                post { onCommandFeedback?.invoke(result) }
            }
            return
        }
        if (mode == CommandMode.WORKER_ASSIGN
            && (unitId == null || productionOptionIndex == null)) return
        commandMode = CommandMode.NONE
        selectedBuildingDefinitionId = null
        selectedBuildingInstanceId = null
        selectedWorkerProductionOption = null
        queueEvent {
            val result = when (mode) {
                CommandMode.MOVE -> gameRenderer.orderMoveAt(x, y, unitId!!)
                CommandMode.ATTACK -> gameRenderer.orderAttackAt(x, y, unitId!!)
                CommandMode.GROUP_SELECT -> ""
                CommandMode.GROUP_MOVE -> ""
                CommandMode.PLACE_BUILDING -> ""
                CommandMode.COLLECT -> gameRenderer.collectBuildingAt(x, y)
                CommandMode.WORKER_ASSIGN -> gameRenderer.assignWorkerAt(
                    x, y, unitId!!, productionOptionIndex!!, 1
                )
                CommandMode.MOVE_BUILDING -> ""
                CommandMode.UPGRADE_BUILDING -> ""
                CommandMode.NONE -> ""
            }
            post { onCommandFeedback?.invoke(result) }
        }
    }

    private fun distance(event: MotionEvent): Float {
        if (event.pointerCount < 2) return 0f
        val dx = event.getX(0) - event.getX(1)
        val dy = event.getY(0) - event.getY(1)
        return kotlin.math.sqrt(dx * dx + dy * dy)
    }
}
