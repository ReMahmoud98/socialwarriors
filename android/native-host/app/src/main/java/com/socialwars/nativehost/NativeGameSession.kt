package com.socialwars.nativehost

/** Resource balances passed to the authoritative native simulation. */
internal data class NativeResources(
    val gold: Long,
    val cash: Long,
    val wood: Long,
    val oil: Long,
    val steel: Long
) {
    init {
        require(gold >= 0 && cash >= 0 && wood >= 0 && oil >= 0 && steel >= 0) {
            "Resource balances cannot be negative"
        }
    }

    internal fun toNativeArray(): LongArray = longArrayOf(gold, cash, wood, oil, steel)
}

internal data class NativeCollectionResult(
    val amount: Long,
    val resource: String,
    val experience: Long,
    val remaining: Long?
)

internal data class NativeWorkerProductionResult(
    val amount: Long,
    val resource: String,
    val buildingInstanceId: Long
)

/** Source-preserved goal text; this is display metadata, not completion state. */
internal data class NativeGoalDefinition(
    val id: Long,
    val title: String,
    val hint: String,
    val description: String,
    val reward: Long
)

/**
 * Owns one persistent Rust world session.
 *
 * All mutations are synchronized because the JNI handle points to mutable native state.
 * The caller must close the session when the game screen is disposed.
 */
internal class NativeGameSession private constructor(initialHandle: Long) : AutoCloseable {
    @Volatile
    private var handle: Long = initialHandle

    // Catalogue prices never change during a session; parse the native catalogue once.
    private val catalogCosts: Map<String, Map<Long, NativeResources>> by lazy(
        LazyThreadSafetyMode.SYNCHRONIZED
    ) {
        val root = org.json.JSONObject(catalogJson())
        buildMap {
            for (collectionName in listOf("buildings", "units")) {
                val definitions = root.optJSONArray(collectionName) ?: continue
                val costs = HashMap<Long, NativeResources>(definitions.length())
                for (index in 0 until definitions.length()) {
                    val entry = definitions.optJSONObject(index) ?: continue
                    val id = entry.optLong("id", -1L)
                    val cost = entry.optJSONObject("cost") ?: continue
                    if (id <= 0L) continue
                    val parsed = runCatching {
                        NativeResources(
                            gold = cost.getLong("gold"),
                            cash = cost.getLong("cash"),
                            wood = cost.getLong("wood"),
                            oil = cost.getLong("oil"),
                            steel = cost.getLong("steel")
                        )
                    }.getOrNull() ?: continue
                    costs[id] = parsed
                }
                put(collectionName, costs)
            }
        }
    }

    private val buildingFootprints: Map<Long, Pair<Int, Int>> by lazy(
        LazyThreadSafetyMode.SYNCHRONIZED
    ) {
        val root = org.json.JSONObject(catalogJson())
        val buildings = root.optJSONArray("buildings") ?: return@lazy emptyMap()
        buildMap(buildings.length()) {
            for (index in 0 until buildings.length()) {
                val entry = buildings.optJSONObject(index) ?: continue
                val id = entry.optLong("id", -1L)
                if (id <= 0L) continue
                val w = entry.optInt("width", 1).coerceAtLeast(1)
                val h = entry.optInt("height", 1).coerceAtLeast(1)
                put(id, w to h)
            }
        }
    }

    fun buildingFootprint(definitionId: Long): Pair<Int, Int>? =
        buildingFootprints[definitionId]

    private fun checkedHandle(): Long {
        check(handle != 0L) { "Native game session is closed" }
        return handle
    }

    @Synchronized
    fun placeBuilding(
        definitionId: Long,
        x: Int,
        y: Int,
        rotationQuadrants: Int = 0
    ): Long {
        // Match the original map-item timestamp: this starts the building's first activation interval.
        val placedAtUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.placeBuilding(
            checkedHandle(), definitionId, x, y, rotationQuadrants, placedAtUnixSeconds
        )
        return checkedInstanceId(result, "place building")
    }

    /** Used only while seeding the fixed starter village; bypasses player construction timers. */
    @Synchronized
    fun placeBuildingInstant(
        definitionId: Long,
        x: Int,
        y: Int,
        rotationQuadrants: Int = 0
    ): Long {
        val result = NativeBridge.placeBuilding(
            checkedHandle(), definitionId, x, y, rotationQuadrants, 0L
        )
        return checkedInstanceId(result, "seed building")
    }

    @Synchronized
    fun moveBuilding(instanceId: Long, x: Int, y: Int) {
        require(instanceId > 0L) { "Building instance ID must be positive" }
        checkStatus(
            NativeBridge.moveBuilding(checkedHandle(), instanceId, x, y),
            "move building"
        )
    }

    @Synchronized
    fun spawnUnit(
        definitionId: Long,
        x: Int,
        y: Int,
        owner: Int
    ): Long {
        val result = NativeBridge.spawnUnit(checkedHandle(), definitionId, x, y, owner)
        return checkedInstanceId(result, "spawn unit")
    }

    @Synchronized
    fun trainUnit(
        definitionId: Long,
        x: Int,
        y: Int,
        owner: Int
    ): Long {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.trainUnit(
            checkedHandle(), definitionId, x, y, owner, nowUnixSeconds
        )
        return checkedInstanceId(result, "train unit")
    }

    @Synchronized
    fun orderMove(unitId: Long, x: Int, y: Int) {
        checkStatus(NativeBridge.orderMove(checkedHandle(), unitId, x, y), "move unit")
    }

    @Synchronized
    fun orderGroupMove(unitIds: List<Long>, x: Int, y: Int) {
        require(unitIds.size in 2..16) { "حدد وحدتين إلى 16 وحدة للحركة الجماعية" }
        require(unitIds.distinct().size == unitIds.size) { "قائمة الوحدات تحتوي على تكرار" }
        val sequence = org.json.JSONObject(snapshotJson()).optLong("command_seq", 0L) + 1L
        val members = org.json.JSONArray()
        unitIds.forEach { members.put(it) }
        val command = org.json.JSONObject()
            .put("seq", sequence)
            .put(
                "command",
                org.json.JSONObject()
                    .put("type", "order_move_group")
                    .put("unit_ids", members)
                    .put("x", x)
                    .put("y", y)
            )
            .toString()
        applyCommandJson(command)
    }

    @Synchronized
    fun orderAttack(unitId: Long, targetBuildingId: Long) {
        checkStatus(
            NativeBridge.orderAttack(checkedHandle(), unitId, targetBuildingId),
            "attack building"
        )
    }

    @Synchronized
    fun collectBuilding(buildingId: Long): NativeCollectionResult {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val values = NativeBridge.collectBuilding(
            checkedHandle(), buildingId, nowUnixSeconds
        ) ?: throw IllegalStateException("Native collection result is unavailable")
        require(values.size == 6) { "Native collection result has an invalid shape" }
        if (values[0].toInt() == -18) {
            throw NativeGameCommandException(
                "collect resources",
                "المبنى غير جاهز لجمع الموارد؛ متبقي ${values[5]} ثانية",
                -18
            )
        }
        if (values[0].toInt() == -24) {
            throw NativeGameCommandException(
                "collect resources",
                "المبنى قيد الإنشاء؛ متبقي ${values[5]} ثانية",
                -24
            )
        }
        checkStatus(values[0].toInt(), "collect resources")
        val resource = when (values[2].toInt()) {
            1 -> "ذهب"
            2 -> "نقد"
            3 -> "خشب"
            4 -> "نفط"
            5 -> "فولاذ"
            else -> throw IllegalStateException("Native collection returned an unknown resource")
        }
        return NativeCollectionResult(
            amount = values[1],
            resource = resource,
            experience = values[4],
            remaining = values[3].takeIf { it >= 0L }
        )
    }

    @Synchronized
    fun assignWorker(
        workerId: Long,
        buildingId: Long,
        optionIndex: Int,
        owner: Int = 1
    ) {
        require(workerId > 0L && buildingId > 0L) { "Worker and building IDs must be positive" }
        require(optionIndex >= 0) { "Production option must be non-negative" }
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        checkStatus(
            NativeBridge.assignWorker(
                checkedHandle(), workerId, buildingId, owner, optionIndex, nowUnixSeconds
            ),
            "assign worker"
        )
    }

    @Synchronized
    fun claimWorkerProduction(workerId: Long): NativeWorkerProductionResult {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val values = NativeBridge.claimWorkerProduction(
            checkedHandle(), workerId, nowUnixSeconds
        ) ?: throw IllegalStateException("Native production result is unavailable")
        require(values.size == 5) { "Native production result has an invalid shape" }
        if (values[0].toInt() == -33) {
            throw NativeGameCommandException(
                "claim worker production",
                "لم ينتهِ عمل العامل؛ متبقي ${values[4]} ثانية",
                -33
            )
        }
        checkStatus(values[0].toInt(), "claim worker production")
        val resource = when (values[2].toInt()) {
            1 -> "ذهب"
            2 -> "نقد"
            3 -> "خشب"
            4 -> "نفط"
            5 -> "فولاذ"
            else -> throw IllegalStateException("Native production returned an unknown resource")
        }
        return NativeWorkerProductionResult(
            amount = values[1],
            resource = resource,
            buildingInstanceId = values[3]
        )
    }

    @Synchronized
    fun grantInventoryItem(itemId: Long, quantity: Int) {
        require(itemId > 0L && quantity > 0) { "Inventory item ID and quantity must be positive" }
        checkStatus(
            NativeBridge.addInventoryItem(checkedHandle(), itemId, quantity),
            "add inventory item"
        )
    }

    @Synchronized
    fun consumeInventoryItem(itemId: Long, quantity: Int) {
        require(itemId > 0L && quantity > 0) { "Inventory item ID and quantity must be positive" }
        checkStatus(
            NativeBridge.removeInventoryItem(checkedHandle(), itemId, quantity),
            "remove inventory item"
        )
    }

    @Synchronized
    fun upgradeBuilding(instanceId: Long): Long {
        require(instanceId > 0L) { "Building instance ID must be positive" }
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.upgradeBuilding(
            checkedHandle(), instanceId, nowUnixSeconds
        )
        if (result > 0L) return result
        checkStatus(result.toInt(), "upgrade building")
        throw IllegalStateException("Native engine returned an invalid upgrade result")
    }

    @Synchronized
    fun collectAllReady(): Int {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.collectAllReady(checkedHandle(), nowUnixSeconds)
        if (result >= 0L) return result.toInt()
        checkStatus(result.toInt(), "collect all resources")
        return 0
    }

    @Synchronized
    fun buyInventoryItem(itemId: Long, quantity: Int) {
        require(itemId > 0L && quantity > 0) { "Inventory item ID and quantity must be positive" }
        checkStatus(
            NativeBridge.buyInventoryItem(checkedHandle(), itemId, quantity),
            "buy inventory item"
        )
    }

    @Synchronized
    fun enqueueTraining(
        definitionId: Long,
        x: Int,
        y: Int,
        owner: Int = 1
    ): Long {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.enqueueTraining(
            checkedHandle(), definitionId, x, y, owner, nowUnixSeconds
        )
        return checkedInstanceId(result, "enqueue unit training")
    }

    @Synchronized
    fun cancelTraining(queueId: Long) {
        require(queueId > 0L) { "Training queue ID must be positive" }
        checkStatus(
            NativeBridge.cancelTraining(checkedHandle(), queueId),
            "cancel training queue"
        )
    }

    @Synchronized
    fun orderAttackUnit(unitId: Long, targetUnitId: Long) {
        checkStatus(
            NativeBridge.orderAttackUnit(checkedHandle(), unitId, targetUnitId),
            "attack unit"
        )
    }

    @Synchronized
    fun startResearch(techId: String) {
        require(techId.isNotBlank()) { "Research tech ID must not be blank" }
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        checkStatus(
            NativeBridge.startResearch(
                checkedHandle(),
                techId.toByteArray(Charsets.UTF_8),
                nowUnixSeconds
            ),
            "start research"
        )
    }

    @Synchronized
    fun cancelResearch() {
        checkStatus(
            NativeBridge.cancelResearch(checkedHandle()),
            "cancel research"
        )
    }

    @Synchronized
    fun startCampaign(stageId: Int) {
        require(stageId > 0) { "Campaign stage ID must be positive" }
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        checkStatus(
            NativeBridge.startCampaign(checkedHandle(), stageId, nowUnixSeconds),
            "start campaign"
        )
    }

    @Synchronized
    fun finishCampaign(): Boolean {
        val nowUnixSeconds = System.currentTimeMillis() / 1_000L
        val result = NativeBridge.finishCampaign(checkedHandle(), nowUnixSeconds)
        if (result < 0) {
            checkStatus(result, "finish campaign")
        }
        return result > 0
    }

    @Synchronized
    fun claimGoal(goalId: Long): Long {
        require(goalId > 0L) { "Goal ID must be positive" }
        val result = NativeBridge.claimGoal(checkedHandle(), goalId)
        if (result < 0L) {
            checkStatus(result.toInt(), "claim goal reward")
        }
        return result
    }

    @Synchronized
    fun worldChecksum(): Long = NativeBridge.worldChecksum(checkedHandle())

    @Synchronized
    fun applyCommandJson(commandJson: String): Long {
        val values = NativeBridge.applyCommandJson(
            checkedHandle(), commandJson.toByteArray(Charsets.UTF_8)
        ) ?: throw IllegalStateException("Verified command result is unavailable")
        require(values.size == 2) { "Verified command result has an invalid shape" }
        checkStatus(values[0].toInt(), "verified command")
        return values[1]
    }

    @Synchronized
    fun canTrainUnit(definitionId: Long): Boolean {
        if (definitionId <= 0L) return false
        val available = org.json.JSONObject(snapshotJson())
            .optJSONArray("available_training_units") ?: return false
        for (index in 0 until available.length()) {
            if (available.optLong(index, -1L) == definitionId) return true
        }
        return false
    }

    @Synchronized
    fun canBuildBuilding(definitionId: Long): Boolean {
        if (definitionId <= 0L) return false
        val unlocked = org.json.JSONObject(snapshotJson())
            .optJSONArray("unlocked_buildings") ?: return false
        for (index in 0 until unlocked.length()) {
            if (unlocked.optLong(index, -1L) == definitionId) return true
        }
        return false
    }

    @Synchronized
    fun canAffordBuilding(definitionId: Long): Boolean =
        canAffordCatalogEntry(definitionId, "buildings")

    @Synchronized
    fun canAffordUnit(definitionId: Long): Boolean =
        canAffordCatalogEntry(definitionId, "units")

    private fun canAffordCatalogEntry(definitionId: Long, collectionName: String): Boolean {
        if (definitionId <= 0L) return false
        val cost = catalogCosts[collectionName]?.get(definitionId) ?: return false
        val balances = org.json.JSONObject(snapshotJson())
            .optJSONObject("resources") ?: return false
        return balances.optLong("gold", -1L) >= cost.gold
            && balances.optLong("cash", -1L) >= cost.cash
            && balances.optLong("wood", -1L) >= cost.wood
            && balances.optLong("oil", -1L) >= cost.oil
            && balances.optLong("steel", -1L) >= cost.steel
    }

    @Synchronized
    fun advanceTick() {
        checkStatus(NativeBridge.advanceSessionTick(checkedHandle()), "advance simulation")
    }

    @Synchronized
    fun save(): ByteArray =
        NativeBridge.saveSession(checkedHandle())
            ?: throw IllegalStateException("Native session could not be saved")

    @Synchronized
    fun snapshotJson(): String =
        NativeBridge.snapshotSession(checkedHandle())
            ?.toString(Charsets.UTF_8)
            ?: throw IllegalStateException("Native scene snapshot is unavailable")

    @Synchronized
    fun catalogJson(): String =
        NativeBridge.catalogSession(checkedHandle())
            ?.toString(Charsets.UTF_8)
            ?: throw IllegalStateException("Native game catalogue is unavailable")

    /**
     * Read source-preserved goal presentation metadata from the native catalogue.
     * No completion, progress, or reward-claim rules are inferred here.
     */
    @Synchronized
    fun goalsCatalog(): List<NativeGoalDefinition> {
        val entries = org.json.JSONObject(catalogJson()).optJSONArray("goals")
            ?: return emptyList()
        val seen = HashSet<Long>()
        return buildList(entries.length()) {
            for (index in 0 until entries.length()) {
                val entry = entries.optJSONObject(index)
                    ?: throw IllegalStateException("Native goal catalogue contains an invalid entry")
                val id = entry.optLong("id", -1L)
                val title = entry.optString("title", "").trim()
                val reward = entry.optLong("reward", -1L)
                require(id > 0L && seen.add(id)) { "Native goal catalogue contains an invalid or duplicate ID" }
                require(title.isNotEmpty() && reward >= 0L) { "Native goal catalogue contains invalid display data" }
                add(
                    NativeGoalDefinition(
                        id = id,
                        title = title,
                        hint = entry.optString("hint", ""),
                        description = entry.optString("description", ""),
                        reward = reward
                    )
                )
            }
        }
    }

    @Synchronized
    override fun close() {
        val current = handle
        if (current != 0L) {
            handle = 0L
            NativeBridge.destroySession(current)
        }
    }

    private fun checkedInstanceId(value: Long, operation: String): Long {
        if (value > 0L) return value
        checkStatus(value.toInt(), operation)
        throw IllegalStateException("Native session returned an invalid instance ID")
    }

    private fun checkStatus(status: Int, operation: String) {
        if (status == 0) return
        val reason = when (status) {
            -1 -> "جلسة اللعب غير صالحة أو أُغلقت"
            -2 -> "الخانة المختارة خارج حدود الخريطة"
            -3 -> "الخانة المختارة مشغولة"
            -4 -> "الموارد غير كافية لتنفيذ العملية"
            -5 -> "الوحدة المطلوبة غير موجودة"
            -6 -> "المبنى المستهدف غير موجود"
            -7 -> "لا يوجد مسار متاح إلى هذه الوجهة؛ اختر مكاناً أقرب أو افتح الطريق"
            -8 -> "تعذر العثور على المسار ضمن حد البحث؛ جرّب وجهة أقرب"
            -9 -> "تعريف المبنى غير موجود في الكتالوج"
            -10 -> "تعريف الوحدة غير موجود في الكتالوج"
            -12 -> "المبنى المطلوب غير موجود"
            -13 -> "هذا المبنى لا يملك مورداً جاهزاً للتحصيل"
            -14 -> "وصل المبنى إلى الحد الأقصى لمرات التحصيل"
            -15 -> "كمية الموارد تتجاوز الحد الرقمي المسموح"
            -16 -> "بيانات المبنى لا تطابق تعريفه الأصلي"
            -17 -> "تجاوز عدّاد التحصيل الحد المسموح"
            -18 -> "المبنى ما زال في فترة انتظار قبل التحصيل التالي"
            -19 -> "وقت التحصيل غير صالح"
            -20 -> "تجاوزت نقاط الخبرة الحد الرقمي المسموح"
            -22 -> "المستوى الحالي لا يسمح بهذه العملية"
            -23 -> "لا يوجد مبنى تدريب مناسب ومتاح لهذه الوحدة"
            -24 -> "المبنى قيد الإنشاء"
            -25 -> "تعذر حساب موعد اكتمال البناء"
            -26 -> "هذه الوحدة ليست عاملاً مؤهلاً للعمل"
            -27 -> "العامل مرتبط بالفعل بمهمة إنتاج"
            -28 -> "المبنى ليس مستودع إنتاج صالحاً"
            -29 -> "وصل المستودع إلى سعة العمال"
            -30 -> "خيار مدة العمل غير صالح"
            -31 -> "تعذر حساب موعد انتهاء العمل"
            -32 -> "كمية الإنتاج المحسوبة غير صالحة"
            -33 -> "لم ينتهِ عمل العامل بعد"
            -34 -> "معرّف عنصر المخزون غير صالح"
            -35 -> "تجاوزت كمية عنصر المخزون الحد المسموح"
            -36 -> "عنصر المخزون غير موجود"
            -37 -> "لا تملك عناصر المخزون المطلوبة للترقية"
            -38 -> "هذا المبنى لا يملك ترقية متاحة"
            -39 -> "مساحة الترقية تتعارض مع مبنى أو وحدة أخرى"
            -40 -> "هذا التعريف غير موجود في متجر البناء الأصلي"
            -41 -> "هذا المبنى ليس مملوكاً للاعب"
            -42 -> "معرّف مالك المبنى غير صالح"
            -43 -> "ملف الحفظ تجاوز الحد الأقصى البالغ 16 MiB"
            -44 -> "هذه الوحدة لا تنتمي إلى اللاعب"
            -45 -> "لا يمكن مهاجمة مبنى أو وحدة تابعة لك"
            -46 -> "وصل عدد السكان إلى الحد المتاح؛ طوّر المساكن أو ارفع السعة السكانية أولاً"
            -47 -> "وصل المخزن للحد الأقصى للموارد؛ طوّر أو ابنِ مستودعاً إضافياً (Silo) لزيادة السعة"
            -48 -> "أمر اللعب غير صالح أو مكرر"
            -49 -> "البحث غير متاح حالياً أو مكتمل بالفعل أو هناك بحث جارٍ"
            -50 -> "المرحلة مغلقة أو هناك معركة حملة نشطة بالفعل"
            -51 -> "المهمة غير موجودة أو تم استلام مكافأتها مسبقاً"
            -52 -> "طابور التدريب ممتلئ أو العنصر غير موجود"
            -53 -> "تعذر قراءة ملف الحفظ القديم؛ تأكد من صحة تنسيق JSON"
            -54 -> "لم تكتمل شروط هذه المهمة بعد"
            else -> "حدث خطأ في محرك اللعبة (رمز $status)"
        }
        throw NativeGameCommandException(operation, reason, status)
    }

    companion object {
        fun create(
            width: Int,
            height: Int,
            resources: NativeResources
        ): NativeGameSession {
            require(width in 1..65535 && height in 1..65535) {
                "World dimensions must fit the native grid"
            }
            val handle = NativeBridge.createSession(width, height, resources.toNativeArray())
            check(handle != 0L) { "Native game session could not be created" }
            return NativeGameSession(handle)
        }

        fun load(saveJson: ByteArray): NativeGameSession {
            require(saveJson.isNotEmpty() && saveJson.size <= 16 * 1024 * 1024) {
                "Save data is empty or exceeds the 16 MiB persistence limit"
            }
            val handle = NativeBridge.loadSession(saveJson)
            check(handle != 0L) { "Native save could not be restored" }
            return NativeGameSession(handle)
        }

        fun loadLegacy(saveJson: ByteArray): NativeGameSession {
            require(saveJson.isNotEmpty() && saveJson.size <= 16 * 1024 * 1024) {
                "Legacy save data is empty or exceeds the 16 MiB persistence limit"
            }
            val handle = NativeBridge.loadLegacySession(saveJson)
            check(handle != 0L) { "تعذر استيراد ملف الحفظ القديم إلى المحرك الأصلي" }
            return NativeGameSession(handle)
        }
    }
}

internal class NativeGameCommandException(
    val operation: String,
    val reason: String,
    val nativeStatus: Int
) : IllegalStateException("$operation failed: $reason")
