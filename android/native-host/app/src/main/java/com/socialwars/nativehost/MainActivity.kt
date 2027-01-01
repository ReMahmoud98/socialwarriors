package com.socialwars.nativehost

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.AtomicFile
import android.text.Editable
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.ImageView
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.HorizontalScrollView
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

class MainActivity : Activity() {
    private lateinit var surface: SocialWarsSurface
    private lateinit var gameSession: NativeGameSession
    private lateinit var audio: NativeAudioAssets
    private lateinit var status: TextView
    private lateinit var resourcesHud: LinearLayout
    private var rootContainer: FrameLayout? = null
    private var controlsPanel: View? = null
    private var campaignBanner: LinearLayout? = null
    private var campaignBannerText: TextView? = null
    private var campaignFinishButton: Button? = null
    private var placementPreviewBar: LinearLayout? = null
    private var placementPreviewText: TextView? = null
    private var placementConfirmButton: Button? = null
    private var uiScale = 1f
    private var workerStatusView: TextView? = null
    private val workerStatusHandler = Handler(Looper.getMainLooper())
    private var workerStatusPanelOpen = false
    private var activityResumed = false
    private val workerStatusRefreshTask = object : Runnable {
        override fun run() {
            if (!activityResumed || !workerStatusPanelOpen) return
            refreshWorkerStatusDisplay()
            workerStatusHandler.postDelayed(this, WORKER_STATUS_REFRESH_INTERVAL_MS)
        }
    }
    private val automaticSaveHandler = Handler(Looper.getMainLooper())
    private val automaticSaveTask = Runnable {
        runCatching {
            if (::surface.isInitialized && ::gameSession.isInitialized) {
                persistWorldAtomically(surface.saveSession())
            }
        }.onFailure { error ->
            if (::status.isInitialized) {
                status.text = error.message ?: "تعذر الحفظ التلقائي"
            }
        }
    }
    private lateinit var experienceValueView: TextView
    private lateinit var populationValueView: TextView
    private val resourceValueViews = ArrayList<TextView>(5)
    private var selectedUnitId: Long? = null
    private var nextSpawnCell = 0
    private var musicMode = 0
    private var restoredAtStartup = false
    private var startupSaveRejected = false
    private var lastTrainingQueueCount = -1
    private var trainingQueueBadgeUpdater: ((Int) -> Unit)? = null
    private var lastCapsLimits: LongArray? = null
    private var shownCampaignOutcomeKey: String? = null

    private val spawnCells = (0..19).flatMap { y ->
        (0..19).map { x -> x to y }
    }.asReversed()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        uiScale = getSharedPreferences(SETTINGS_FILE, MODE_PRIVATE)
            .getFloat(UI_SCALE_KEY, DEFAULT_UI_SCALE)
            .coerceIn(MIN_UI_SCALE, MAX_UI_SCALE)
        window.decorView.systemUiVisibility = (
            View.SYSTEM_UI_FLAG_FULLSCREEN
                or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
            )

        gameSession = restoreOrCreateStartingSession()
        audio = NativeAudioAssets(this)
        val audioPreferences = getSharedPreferences(SETTINGS_FILE, MODE_PRIVATE)
        audio.setEffectsEnabled(audioPreferences.getBoolean(EFFECTS_ENABLED_KEY, true))
        audio.setEffectsVolume(audioPreferences.getFloat(EFFECTS_VOLUME_KEY, 0.85f))
        audio.setMusicVolume(audioPreferences.getFloat(MUSIC_VOLUME_KEY, 0.35f))
        musicMode = audioPreferences.getInt(MUSIC_MODE_KEY, 0).coerceIn(0, 2)
        when (musicMode) {
            1 -> audio.setMusicEnabled(true, battleTrack = false)
            2 -> audio.setMusicEnabled(true, battleTrack = true)
        }
        surface = SocialWarsSurface(this, gameSession)
        surface.onCombatSound = { soundName -> audio.play(soundName) }
        surface.onUnitSelected = { instanceId ->
            selectedUnitId = instanceId
            refreshWorkerStatusDisplay()
            if (instanceId != null) {
                status.text = "تم تحديد الوحدة #$instanceId"
            } else {
                status.text = "لم يتم تحديد وحدة"
            }
        }
        val root = FrameLayout(this).apply {
            addView(surface, FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            ))
        }
        rootContainer = root
        status = TextView(this).apply {
            text = "SOCIAL WARS  •  NATIVE SESSION  •  ENGINE ${NativeBridge.protocolVersion()}"
            setTextColor(0xFFE8F0F7.toInt())
            textSize = 12f
            setPadding(18, 12, 18, 12)
            setBackgroundColor(0xCC0B1724.toInt())
        }
        root.addView(status, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.WRAP_CONTENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.START
        ))
        resourcesHud = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(8, 5, 8, 5)
            setBackgroundColor(0xCC0B1724.toInt())
        }
        val resourceArtwork = listOf(
            "ذهب" to "res_packs/res_g_1.png",
            "نقد" to "expansion_cash.jpg",
            "خشب" to "res_packs/res_w_1.png",
            "نفط" to "res_packs/res_o_1.png",
            "فولاذ" to "res_packs/res_s_1.png"
        )
        resourceArtwork.forEach { (label, assetPath) ->
            val item = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
                setPadding(5, 2, 5, 2)
                contentDescription = label
            }
            val image = ImageView(this).apply {
                NativeUiAssets.drawable(this@MainActivity, assetPath)?.let { setImageDrawable(it) }
                scaleType = ImageView.ScaleType.FIT_CENTER
                contentDescription = label
            }
            item.addView(image, LinearLayout.LayoutParams(
                (22 * resources.displayMetrics.density).toInt(),
                (22 * resources.displayMetrics.density).toInt()
            ))
            val value = TextView(this).apply {
                text = "0"
                setTextColor(0xFFFFE6A6.toInt())
                textSize = 10f
                setPadding(3, 0, 3, 0)
                textDirection = View.TEXT_DIRECTION_LTR
            }
            resourceValueViews.add(value)
            item.addView(value, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            resourcesHud.addView(item, LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
            ))
        }
        experienceValueView = TextView(this).apply {
            text = "XP 0"
            setTextColor(0xFFFFD36E.toInt())
            textSize = 10f
            setPadding(8, 0, 8, 0)
            textDirection = View.TEXT_DIRECTION_LTR
        }
        resourcesHud.addView(experienceValueView, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        populationValueView = TextView(this).apply {
            text = "سكان 0/0"
            setTextColor(0xFFD5E0EA.toInt())
            textSize = 10f
            setPadding(5, 0, 5, 0)
            textDirection = View.TEXT_DIRECTION_LOCALE
        }
        resourcesHud.addView(populationValueView, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        root.addView(resourcesHud, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.CENTER_HORIZONTAL
        ).apply {
            topMargin = (42 * resources.displayMetrics.density).toInt()
        })

        val bannerText = TextView(this).apply {
            text = ""
            setTextColor(0xFFFFE6A6.toInt())
            textSize = 11f
            setPadding(8, 4, 8, 4)
        }
        campaignBannerText = bannerText
        val finishCampaignBtn = makeButton("إنهاء المعركة") {
            finishActiveCampaign()
        }
        campaignFinishButton = finishCampaignBtn
        val banner = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(12, 4, 12, 4)
            setBackgroundColor(0xDD2E1216.toInt())
            visibility = View.GONE
            addView(bannerText, LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
            ))
            addView(finishCampaignBtn, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        campaignBanner = banner
        root.addView(banner, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.CENTER_HORIZONTAL
        ).apply {
            topMargin = (78 * resources.displayMetrics.density).toInt()
        })

        val previewLabel = TextView(this).apply {
            text = "اضغط على الخريطة لمعاينة مكان البناء"
            setTextColor(0xFFE8F0F7.toInt())
            textSize = 12f
            setPadding(10, 4, 10, 4)
        }
        placementPreviewText = previewLabel
        val confirmBtn = makeButton("تأكيد البناء") {
            surface.confirmPendingPlacement()
        }.apply {
            isEnabled = false
        }
        placementConfirmButton = confirmBtn
        val rotateBtn = makeButton("تدوير") {
            surface.rotatePendingPlacement()
        }
        val cancelPreviewBtn = makeButton("إلغاء") {
            surface.cancelCommandMode()
        }
        val previewBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(10, 6, 10, 6)
            setBackgroundColor(0xEE102433.toInt())
            visibility = View.GONE
            addView(previewLabel, LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
            ))
            addView(rotateBtn, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(confirmBtn, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(cancelPreviewBtn, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        placementPreviewBar = previewBar
        root.addView(previewBar, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.CENTER_HORIZONTAL
        ).apply {
            topMargin = (116 * resources.displayMetrics.density).toInt()
        })

        if (restoredAtStartup) {
            status.text = "تم استعادة عالمك تلقائياً"
            root.post { maybeShowOfflineSummaryDialog() }
        } else if (startupSaveRejected) {
            status.text = "تعذر قراءة الحفظ السابق؛ تم إنشاء عالم جديد"
        }
        surface.onPlacementPreviewChanged = { active, x, y, valid ->
            previewBar.visibility = if (active) View.VISIBLE else View.GONE
            confirmBtn.isEnabled = active && valid
            previewLabel.text = when {
                !active -> ""
                x == 0 && y == 0 && !valid -> "اضغط على الخريطة لمعاينة مكان البناء"
                valid -> "معاينة صالحة ($x, $y) — اضغط تأكيد البناء"
                else -> "موقع غير صالح ($x, $y)"
            }
        }
        surface.onSnapshotUpdated = { snapshot ->
            updateLiveSnapshotUi(snapshot)
        }
        surface.onCommandFeedback = { message ->
            status.text = message
            refreshWorkerStatusDisplay()
            if (listOf(
                "تم وضع المبنى",
                "تم إصدار أمر الحركة",
                "تم إصدار أمر الهجوم",
                "تم تحصيل",
                "تم إسناد العامل",
                "تم نقل المبنى",
                "بدأت ترقية المبنى",
                "بدأ عمل العامل",
                "تم استلام +"
            ).any { prefix -> message.startsWith(prefix) }) {
                requestAutomaticSave()
            }
            when {
                message.startsWith("تم وضع المبنى") -> audio.play("construcc.mp3")
                message.startsWith("تم إصدار أمر الحركة") -> audio.play("100_enabled2.mp3")
                message.startsWith("تم إصدار أمر الهجوم") -> audio.play("RobotShot1.mp3")
                message.startsWith("تم تحصيل") -> audio.play("collect.mp3")
            }
        }
        surface.onWorldStatus = { message -> updateResourceHud(message) }
        val initialControls = buildControls()
        controlsPanel = initialControls
        root.addView(initialControls, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM
        ))
        setContentView(root)
    }

    private fun updateLiveSnapshotUi(snapshot: org.json.JSONObject) {
        val activeCampaign = snapshot.optJSONObject("active_campaign")
        val banner = campaignBanner
        val bannerText = campaignBannerText
        val finishBtn = campaignFinishButton
        if (banner != null && bannerText != null && finishBtn != null) {
            if (activeCampaign == null) {
                banner.visibility = View.GONE
                shownCampaignOutcomeKey = null
            } else {
                banner.visibility = View.VISIBLE
                val stageId = activeCampaign.optInt("stage_id", 0)
                val title = activeCampaign.optString("title", "حملة عسكرية")
                val outcome = activeCampaign.optString("outcome", "ongoing")
                val enemyBuildings = activeCampaign.optInt("enemy_buildings_left", 0)
                val enemyUnits = activeCampaign.optInt("enemy_units_left", 0)
                val playerUnits = activeCampaign.optInt("player_units_left", 0)
                val stateLabel = when (outcome) {
                    "victory" -> "انتصار! اضغط لاستلام المكافأة والعودة"
                    "defeat" -> "هزيمة — اضغط للعودة إلى إمبراطوريتك"
                    else -> "أعداء: $enemyBuildings مبانٍ / $enemyUnits وحدات • قواتك: $playerUnits"
                }
                bannerText.text = "$title • $stateLabel"
                finishBtn.text = when (outcome) {
                    "victory" -> "استلام والعودة"
                    "defeat" -> "العودة للقاعدة"
                    else -> "انسحاب"
                }
                banner.setBackgroundColor(
                    when (outcome) {
                        "victory" -> 0xDD144028.toInt()
                        "defeat" -> 0xDD441418.toInt()
                        else -> 0xDD2E1216.toInt()
                    }
                )
                if (outcome == "victory" || outcome == "defeat") {
                    val outcomeKey = "$stageId:$outcome"
                    if (shownCampaignOutcomeKey != outcomeKey && activityResumed) {
                        shownCampaignOutcomeKey = outcomeKey
                        showCampaignOutcomeDialog(snapshot, stageId, title, outcome == "victory")
                    }
                } else {
                    shownCampaignOutcomeKey = null
                }
            }
        }
        val queueLen = snapshot.optJSONArray("training_queue")?.length() ?: 0
        if (queueLen != lastTrainingQueueCount) {
            lastTrainingQueueCount = queueLen
            trainingQueueBadgeUpdater?.invoke(queueLen)
        }
        val storage = snapshot.optJSONObject("storage")
        if (storage != null && storage.optBoolean("caps_active", false)) {
            val res = snapshot.optJSONObject("resources")
            val limits = storage.optJSONObject("effective_limits")
            if (res != null && limits != null && resourceValueViews.size >= 5) {
                val gLim = limits.optLong("gold")
                val wLim = limits.optLong("wood")
                val oLim = limits.optLong("oil")
                val sLim = limits.optLong("steel")
                lastCapsLimits = longArrayOf(gLim, 0L, wLim, oLim, sLim)
                resourceValueViews[0].text = "${res.optLong("gold")}/$gLim"
                resourceValueViews[1].text = res.optLong("cash").toString()
                resourceValueViews[2].text = "${res.optLong("wood")}/$wLim"
                resourceValueViews[3].text = "${res.optLong("oil")}/$oLim"
                resourceValueViews[4].text = "${res.optLong("steel")}/$sLim"
            }
        } else {
            lastCapsLimits = null
        }
    }

    private fun updateResourceHud(message: String) {
        val amounts = Regex("\\d+").findAll(message).mapNotNull {
            it.value.toLongOrNull()
        }.toList()
        if (amounts.size >= resourceValueViews.size + 1) {
            val caps = lastCapsLimits
            resourceValueViews.forEachIndexed { index, view ->
                val cap = if (caps != null && index in caps.indices && caps[index] > 0L) {
                    caps[index]
                } else {
                    0L
                }
                view.text = if (cap > 0L) "${amounts[index]}/$cap" else amounts[index].toString()
            }
            val populationMatch = Regex("السكان\\s*:\\s*(\\d+)/(\\d+)")
                .find(message)
            val availableMatch = Regex("متاح\\s*:\\s*(\\d+)").find(message)
            if (populationMatch != null) {
                val used = populationMatch.groupValues[1]
                val capacity = populationMatch.groupValues[2]
                val available = availableMatch?.groupValues?.getOrNull(1)
                populationValueView.text = if (available != null) {
                    "سكان " + used + "/" + capacity + " (+" + available + ")"
                } else {
                    "سكان " + used + "/" + capacity
                }
            }
            val experience = amounts[resourceValueViews.size]
            val level = amounts.getOrNull(resourceValueViews.size + 1)
            val levelName = Regex("المستوى\\s+\\d+\\s+\\(([^)]*)\\)")
                .find(message)?.groupValues?.getOrNull(1)
            val remaining = amounts.getOrNull(resourceValueViews.size + 2)
            experienceValueView.text = buildString {
                append("XP $experience")
                if (level != null) {
                    append(" • مستوى $level")
                    if (!levelName.isNullOrBlank()) append(" $levelName")
                }
                if (remaining != null) append(" • التالي $remaining")
                else append(" • الحد الأعلى")
            }
        }
    }

    private fun restoreOrCreateStartingSession(): NativeGameSession {
        val file = File(filesDir, SAVE_FILE)
        val backup = File(filesDir, "$SAVE_FILE.bak")
        if (file.isFile || backup.isFile) {
            runCatching {
                NativeGameSession.load(readWorldSaveAtomically())
            }.onSuccess {
                restoredAtStartup = true
                return it
            }.onFailure {
                startupSaveRejected = true
            }
        }
        return createStartingSession()
    }

    private fun createStartingSession(): NativeGameSession {
        val session = NativeGameSession.create(
            width = 20,
            height = 20,
            resources = NativeResources(
                gold = 20_000,
                cash = 2_000,
                wood = 5_000,
                oil = 5_000,
                steel = 12_000
            )
        )
        try {
            // Starter village from original 1.5.4 definitions, costs and footprints.
            session.placeBuildingInstant(1, 1, 1)       // House I
            session.placeBuildingInstant(26, 4, 1)      // Command Center
            session.placeBuildingInstant(40, 9, 1)      // Jeep Garage I
            session.placeBuildingInstant(22, 1, 4)      // Turret I
            session.placeBuildingInstant(2, 1, 5)       // Wood Factory I
            session.placeBuildingInstant(3, 4, 6)       // Oil Factory I
            session.placeBuildingInstant(18, 8, 6)      // Market I
            session.placeBuildingInstant(28, 0, 8)      // Hospital
            session.placeBuildingInstant(4, 6, 8)       // Steel Factory I
            session.placeBuildingInstant(5, 6, 5)       // Gold Factory I
            session.placeBuildingInstant(30, 12, 6)     // Academy I
            session.placeBuildingInstant(47, 13, 0)     // House II
            session.placeBuildingInstant(50, 13, 3)     // Bunker I
            session.placeBuildingInstant(54, 13, 9)     // Helicopter Hangar I
            session.placeBuildingInstant(61, 4, 12)     // Allies Building
            session.placeBuildingInstant(89, 0, 12)     // Nuclear Plant
            session.placeBuildingInstant(37, 8, 11)     // Hangar I
            session.placeBuildingInstant(92, 2, 7)      // Apple Tree
            session.placeBuildingInstant(92, 3, 7)      // Apple Tree
            session.placeBuildingInstant(93, 15, 3)     // Pear Tree
            session.placeBuildingInstant(93, 15, 4)     // Pear Tree
            session.placeBuildingInstant(108, 16, 0)    // Grape Field
            session.placeBuildingInstant(109, 16, 4)    // Corn Field
            session.placeBuildingInstant(128, 16, 8)    // Rocket Launcher
            session.placeBuildingInstant(134, 0, 16)    // Field Hospital
            session.placeBuildingInstant(66, 3, 16)     // Stoneage
            session.placeBuildingInstant(168, 8, 16)    // Skylander Hangar
            session.placeBuildingInstant(283, 12, 16)   // Reptile Gun Academy
            session.placeBuildingInstant(10051, 16, 12) // Chained Assault Pack
            session.placeBuildingInstant(10053, 16, 16) // Chained Spider Bot

            session.spawnUnit(1001, 4, 5, 1)     // Worker I
            session.spawnUnit(1002, 6, 7, 1)     // Red Tank
            session.spawnUnit(1006, 7, 7, 1)     // Killer Bazooka Jeep
            selectedUnitId = session.spawnUnit(1007, 5, 8, 1) // Soldier
            session.spawnUnit(1008, 4, 9, 1)     // Bazooka
            session.spawnUnit(1010, 5, 9, 1)     // APC
            session.spawnUnit(1015, 6, 10, 1)    // Aircraft
            session.spawnUnit(1287, 7, 10, 1)    // Avenger Mech
            session.spawnUnit(1017, 8, 10, 1)    // General Mike
            session.spawnUnit(1019, 9, 10, 1)    // Ship
            session.spawnUnit(1027, 10, 10, 1)   // Helicopter
            session.spawnUnit(1245, 7, 19, 1)  // Reptile Gun
            return session
        } catch (error: Exception) {
            session.close()
            throw error
        }
    }

    private fun buildControls(): View {
        lastTrainingQueueCount = -1
        val controls = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(6, 3, 6, 5)
            setBackgroundColor(0xDD0B1724.toInt())
        }

        val sourceCatalog = org.json.JSONObject(surface.catalogJson())
        val initialSnapshot = org.json.JSONObject(surface.snapshotJson())
        val trainingItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val trainingItemsScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(trainingItems)
        }
        var unitSearchQuery = ""
        val trainingSummary = TextView(this).apply {
            textSize = 11f * uiScale
            setTextColor(0xFFD5E0EA.toInt())
            setPadding((10 * uiScale).toInt(), (6 * uiScale).toInt(), (10 * uiScale).toInt(), (6 * uiScale).toInt())
            setBackgroundColor(0xAA0B1724.toInt())
        }
        val unitRecords = sourceCatalog.optJSONArray("units")
        fun renderTrainingItems() {
            trainingItems.removeAllViews()
            val currentSnapshot = org.json.JSONObject(surface.snapshotJson())
            val population = currentSnapshot.optJSONObject("population")
            val populationUsed = population?.optLong("used", 0L) ?: 0L
            val populationCapacity = population?.optLong("estimated_capacity", 0L) ?: 0L
            val availablePopulation = (populationCapacity - populationUsed).coerceAtLeast(0L)
            val availableTrainingIds = HashSet<Long>()
            currentSnapshot.optJSONArray("available_training_units")?.let { available ->
                for (index in 0 until available.length()) {
                    available.optLong(index, -1L).takeIf { it > 0L }
                        ?.let(availableTrainingIds::add)
                }
            }
            val availableUnits = if (unitRecords == null) emptyList() else {
                (0 until unitRecords.length()).mapNotNull { index ->
                    unitRecords.optJSONObject(index)
                }.filter { record ->
                    availableTrainingIds.contains(record.optLong("id", -1L))
                        && (unitSearchQuery.isBlank()
                            || record.optString("name").contains(unitSearchQuery, ignoreCase = true))
                }.sortedBy { record -> record.optString("name") }
            }
            trainingSummary.text =
                "وحدات متاحة من المباني: " + availableUnits.size +
                    "  •  السكان: " + populationUsed + "/" + populationCapacity +
                    "  •  السعة المتبقية: " + availablePopulation
            val useQueueMode = (trainingPaletteTimedCheckBox?.isChecked == true)
            availableUnits.forEach { record ->
                val definitionId = record.optLong("id", -1L)
                val label = record.optString("name", "وحدة $definitionId")
                val spriteKey = record.optString("sprite_key")
                    .removePrefix("sprites/")
                    .removeSuffix(".swf")
                val requiredPopulation = record.optLong("population", 0L)
                val details = "ضرر ${record.optInt("damage")} • مدى ${record.optInt("attack_range")} • سكان ${requiredPopulation}\nتكلفة: ${formatResourceCost(record.optJSONObject("cost"))} • المتاح: ${availablePopulation}"
                trainingItems.addView(
                    paletteButton(label, "button_popupRecruitment.png", spriteKey, details) {
                        if (requiredPopulation > availablePopulation) {
                            status.text = "السعة السكانية غير كافية لهذه الوحدة؛ المتاح حالياً " +
                                availablePopulation + " والمطلوب " + requiredPopulation
                        } else if (useQueueMode) {
                            enqueueUnitTraining(definitionId, label)
                            renderTrainingItems()
                        } else {
                            trainUnit(definitionId, label)
                            renderTrainingItems()
                        }
                    }
                )
            }
            if (availableUnits.isEmpty()) {
                trainingItems.addView(TextView(this).apply {
                    text = "لا توجد وحدات متاحة للتدريب؛ تحقق من المباني التدريبية"
                    setTextColor(0xFFE8F0F7.toInt())
                    setPadding(14, 12, 14, 12)
                })
            }
        }
        val queueButton = makeButton("طابور التدريب") {
            showTrainingQueueDialog()
        }
        trainingQueueBadgeUpdater = { count ->
            queueButton.text = if (count > 0) "طابور ($count)" else "طابور التدريب"
        }
        val timedCheckBox = CheckBox(this).apply {
            text = "تدريب مؤقت في الطابور"
            textSize = 11f * uiScale
            setTextColor(0xFFD5E0EA.toInt())
            isChecked = false
            setOnCheckedChangeListener { _, _ -> renderTrainingItems() }
        }
        trainingPaletteTimedCheckBox = timedCheckBox
        val trainingHeaderRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(timedCheckBox, LinearLayout.LayoutParams(
                0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
            ))
            addView(queueButton, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        renderTrainingItems()
        val trainingSearch = EditText(this).apply {
            hint = "ابحث عن وحدة متاحة للتدريب"
            textSize = 11f * uiScale
            singleLine = true
            setTextColor(0xFFE8F0F7.toInt())
            setHintTextColor(0xFF9BAAB8.toInt())
            setPadding(12, 4, 12, 4)
            setBackgroundColor(0xAA0B1724.toInt())
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(
                    text: CharSequence?, start: Int, count: Int, after: Int
                ) = Unit

                override fun onTextChanged(
                    text: CharSequence?, start: Int, before: Int, count: Int
                ) {
                    unitSearchQuery = text?.toString()?.trim().orEmpty()
                    renderTrainingItems()
                    trainingItemsScroll.scrollTo(0, 0)
                }

                override fun afterTextChanged(text: Editable?) = Unit
            })
        }
        val trainingPalette = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            addView(trainingSummary, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(trainingHeaderRow, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(trainingSearch, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(trainingItemsScroll, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }

        val buildingItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val buildingRecords = sourceCatalog.optJSONArray("buildings")
        val storeBuildings = if (buildingRecords == null) emptyList() else {
            (0 until buildingRecords.length()).mapNotNull { index ->
                buildingRecords.optJSONObject(index)
            }.filter { record ->
                record.optBoolean("in_store", false)
            }.sortedWith(
                compareBy<org.json.JSONObject> { it.optInt("category_id") }
                    .thenBy { it.optInt("subcategory_id") }
                    .thenBy { it.optInt("display_order") }
                    .thenBy { it.optLong("id") }
            )
        }
        var activeBuildingCategory: Int? = null
        var buildingSearchQuery = ""
        var showOnlyUnlockedBuildings = false
        fun renderBuildingItems(categoryFilter: Int?) {
            activeBuildingCategory = categoryFilter
            val currentLevel = org.json.JSONObject(surface.snapshotJson())
                .optInt("level", initialSnapshot.optInt("level", 1))
            buildingItems.removeAllViews()
            val visibleBuildings = storeBuildings.filter { record ->
                val categoryMatches = categoryFilter == null
                    || record.optInt("category_id") == categoryFilter
                val queryMatches = buildingSearchQuery.isBlank()
                    || record.optString("name").contains(buildingSearchQuery, ignoreCase = true)
                    || record.optString("category_name").contains(buildingSearchQuery, ignoreCase = true)
                    || record.optString("subcategory_name").contains(buildingSearchQuery, ignoreCase = true)
                val levelMatches = !showOnlyUnlockedBuildings ||
                    record.optInt("min_level", 1) <= currentLevel
                categoryMatches && queryMatches && levelMatches
            }
            visibleBuildings.forEach { record ->
                val definitionId = record.optLong("id", -1L)
                val sourceName = record.optString("name", "مبنى $definitionId")
                val requiredLevel = record.optInt("min_level", 1)
                val label = if (requiredLevel > currentLevel) {
                    "$sourceName • مستوى $requiredLevel"
                } else {
                    sourceName
                }
                val spriteKey = record.optString("sprite_key")
                    .removePrefix("sprites/")
                    .removeSuffix(".swf")
                val size = "${record.optInt("width")}×${record.optInt("height")}"
                val category = record.optString("category_name")
                val subcategory = record.optString("subcategory_name")
                val categoryPath = listOf(category, subcategory)
                    .filter { it.isNotBlank() }.joinToString(" / ")
                val details = (if (categoryPath.isNotBlank()) "$categoryPath • " else "") +
                    "$size • مستوى $requiredLevel\nالتكلفة: ${formatResourceCost(record.optJSONObject("cost"))}"
                buildingItems.addView(
                    paletteButton(label, "button_generic_openBuilding.png", spriteKey, details) {
                        if (surface.setPlaceBuildingMode(definitionId)) {
                            status.text = "اختر مكان: $sourceName"
                        }
                    }
                )
            }
            if (visibleBuildings.isEmpty()) {
                buildingItems.addView(TextView(this).apply {
                    text = when {
                        storeBuildings.isEmpty() -> "تعذر تحميل مباني المتجر الأصلي"
                        buildingSearchQuery.isNotBlank() -> "لا توجد مبانٍ مطابقة للبحث"
                        showOnlyUnlockedBuildings -> "لا توجد مبانٍ متاحة في هذه الفئة بمستواك الحالي"
                        else -> "لا توجد مبانٍ في هذه الفئة"
                    }
                    setTextColor(0xFFE8F0F7.toInt())
                    setPadding(14, 12, 14, 12)
                })
            }
        }
        renderBuildingItems(null)
        val buildingItemsScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(buildingItems)
        }

        val categoryButtons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        categoryButtons.addView(makeButton("الكل") {
            renderBuildingItems(null)
            buildingItemsScroll.scrollTo(0, 0)
        }, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        val sourceCategories = storeBuildings
            .distinctBy { it.optInt("category_id") }
            .sortedBy { it.optInt("category_id") }
        sourceCategories.forEach { record ->
            val categoryId = record.optInt("category_id")
            val categoryName = record.optString("category_name")
                .ifBlank { "فئة $categoryId" }
            categoryButtons.addView(makeButton(categoryName) {
                renderBuildingItems(categoryId)
                buildingItemsScroll.scrollTo(0, 0)
                status.text = "فئة البناء: $categoryName"
            }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        val categoryScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(categoryButtons)
        }
        val buildingSearch = EditText(this).apply {
            hint = "ابحث عن مبنى أو فئة"
            textSize = 11f * uiScale
            singleLine = true
            setTextColor(0xFFE8F0F7.toInt())
            setHintTextColor(0xFF9BAAB8.toInt())
            setPadding(12, 4, 12, 4)
            setBackgroundColor(0xAA0B1724.toInt())
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(
                    text: CharSequence?, start: Int, count: Int, after: Int
                ) = Unit

                override fun onTextChanged(
                    text: CharSequence?, start: Int, before: Int, count: Int
                ) {
                    buildingSearchQuery = text?.toString()?.trim().orEmpty()
                    renderBuildingItems(activeBuildingCategory)
                    buildingItemsScroll.scrollTo(0, 0)
                }

                override fun afterTextChanged(text: Editable?) = Unit
            })
        }
        val unlockedBuildingFilter = CheckBox(this).apply {
            text = "المباني المتاحة بمستواي فقط"
            textSize = 11f
            setTextColor(0xFFD5E0EA.toInt())
            setPadding(10, 3, 10, 3)
            setOnCheckedChangeListener { _, checked ->
                showOnlyUnlockedBuildings = checked
                renderBuildingItems(activeBuildingCategory)
                buildingItemsScroll.scrollTo(0, 0)
            }
        }
        val buildingPalette = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            addView(buildingSearch, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(unlockedBuildingFilter, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(categoryScroll, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(buildingItemsScroll, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }

        val workerPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
        }
        val economyPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
        }
        val workerStatus = TextView(this).apply {
            text = "حدد عاملاً من الخريطة لعرض حالة الإنتاج"
            textSize = 11f
            setTextColor(0xFFD5E0EA.toInt())
            setPadding(10, 6, 10, 6)
            setBackgroundColor(0xAA0B1724.toInt())
            maxLines = 2
            maxWidth = (resources.displayMetrics.widthPixels * 0.72f).toInt()
        }
        workerStatusView = workerStatus
        var openPalette = 0
        fun togglePalette(requested: Int) {
            openPalette = if (openPalette == requested) 0 else requested
            workerStatusPanelOpen = openPalette == 3
            updateWorkerStatusRefresh()
            if (openPalette == 3) refreshWorkerStatusDisplay()
            if (openPalette == 1) {
                renderTrainingItems()
                trainingItemsScroll.scrollTo(0, 0)
            }
            if (openPalette == 2) {
                renderBuildingItems(activeBuildingCategory)
                buildingItemsScroll.scrollTo(0, 0)
            }
            trainingPalette.visibility = if (openPalette == 1) View.VISIBLE else View.GONE
            buildingPalette.visibility = if (openPalette == 2) View.VISIBLE else View.GONE
            workerPalette.visibility = if (openPalette == 3) View.VISIBLE else View.GONE
            economyPalette.visibility = if (openPalette == 4) View.VISIBLE else View.GONE
            status.text = when (openPalette) {
                1 -> "اختر وحدة من صور Social Wars الأصلية"
                2 -> "اختر مبنى أو مورداً من الكتالوج الأصلي"
                3 -> "حدد عاملاً واختر مدة العمل أو استلم الإنتاج"
                4 -> "المخزون والترقيات"
                else -> "الخريطة جاهزة"
            }
        }

        val workerItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        // Read shift durations and multipliers from the preserved native catalogue.
        // This keeps the Android controls aligned with source data instead of hardcoded values.
        val workerShiftOptions = buildList {
            try {
                val options = org.json.JSONObject(surface.snapshotJson())
                    .optJSONArray("production_options")
                if (options != null) {
                    for (index in 0 until options.length()) {
                        val option = options.optJSONObject(index) ?: continue
                        val durationSeconds = option.optLong("duration_seconds", 0L)
                        val multiplierMilli = option.optInt("multiplier_milli", 0)
                        if (durationSeconds <= 0L || multiplierMilli <= 0) continue

                        val durationLabel = when {
                            durationSeconds % 3600L == 0L -> "${durationSeconds / 3600L}س"
                            durationSeconds % 60L == 0L -> "${durationSeconds / 60L}د"
                            else -> "${durationSeconds}ث"
                        }
                        val multiplierLabel = (multiplierMilli / 1000.0)
                            .toString().removeSuffix(".0")
                        add("$durationLabel ×$multiplierLabel" to index)
                    }
                }
            } catch (error: Exception) {
                status.text = error.message ?: "تعذر تحميل مدد إنتاج العمال"
            }
        }
        if (workerShiftOptions.isEmpty()) {
            workerItems.addView(makeButton("مدد الإنتاج غير متاحة") {
                status.text = "تعذر قراءة إعدادات إنتاج العمال من الكتالوج"
            }, weightedParams())
        } else {
            workerShiftOptions.forEach { (label, optionIndex) ->
                workerItems.addView(makeButton(label) {
                    val workerId = selectedUnitId
                    if (workerId == null) {
                        status.text = "حدد عاملاً أولاً من الخريطة"
                    } else {
                        togglePalette(0)
                        surface.setWorkerProductionMode(workerId, optionIndex)
                    }
                }, weightedParams())
            }
        }
        workerItems.addView(makeButton("استلام") {
            val workerId = selectedUnitId
            if (workerId == null) status.text = "حدد العامل الذي انتهت مهمته"
            else {
                togglePalette(0)
                surface.claimWorkerProduction(workerId)
            }
        }, weightedParams())
        val workerContent = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(workerStatus, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(workerItems, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        workerPalette.addView(workerContent)

        val economyItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        economyItems.addView(makeButton("المخزون/متجر") {
            togglePalette(0)
            showInventoryDialog()
        }, weightedParams())
        economyItems.addView(makeButton("الأبحاث") {
            togglePalette(0)
            showResearchDialog()
        }, weightedParams())
        economyItems.addView(makeButton("الحملات") {
            togglePalette(0)
            showCampaignsDialog()
        }, weightedParams())
        economyItems.addView(makeButton("اسم الإمبراطورية") {
            togglePalette(0)
            showEmpireNameDialog()
        }, weightedParams())
        economyItems.addView(makeButton("الأهداف") {
            togglePalette(0)
            showGoalsDialog()
        }, weightedParams())
        economyItems.addView(makeButton("ترقيات") {
            togglePalette(0)
            showUpgradeDialog()
        }, weightedParams())
        economyItems.addView(makeButton("متابعة") {
            togglePalette(0)
            showBuildingStatusDialog()
        }, weightedParams())
        economyItems.addView(makeButton("استيراد قديم") {
            togglePalette(0)
            showLegacyImportDialog()
        }, weightedParams())
        economyItems.addView(makeButton("إعدادات") {
            togglePalette(0)
            showSettingsDialog()
        }, weightedParams())
        economyPalette.addView(economyItems)

        val commands = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        commands.addView(makeButton("وحدات", "button_popupRecruitment.png") {
            togglePalette(1)
        }, commandParams())
        commands.addView(makeButton("مباني", "button_generic_openBuilding.png") {
            togglePalette(2)
        }, commandParams())
        commands.addView(makeButton("عمال") {
            togglePalette(3)
        }, commandParams())
        commands.addView(makeButton("اقتصاد") {
            togglePalette(4)
        }, commandParams())
        commands.addView(makeButton("حملات") {
            togglePalette(0)
            showCampaignsDialog()
        }, commandParams())
        commands.addView(makeButton("أبحاث") {
            togglePalette(0)
            showResearchDialog()
        }, commandParams())
        commands.addView(makeButton("تحصيل الكل") {
            togglePalette(0)
            collectAllReadyResources()
        }, commandParams())
        commands.addView(makeButton("حركة") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else {
                togglePalette(0)
                surface.setMoveMode(unitId)
            }
        }, commandParams())
        commands.addView(makeButton("تحديد مجموعة") {
            togglePalette(0)
            surface.beginGroupMoveSelection()
        }, commandParams())
        commands.addView(makeButton("تحريك المجموعة") {
            togglePalette(0)
            surface.confirmGroupMoveSelection()
        }, commandParams())
        commands.addView(makeButton("هجوم") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else {
                togglePalette(0)
                surface.setAttackMode(unitId)
            }
        }, commandParams())
        commands.addView(makeButton("نقل مبنى") {
            togglePalette(0)
            surface.setBuildingMoveMode()
        }, commandParams())
        commands.addView(makeButton("تحصيل") {
            togglePalette(0)
            surface.setCollectMode()
        }, commandParams())
        commands.addView(makeButton("موسيقى") { toggleMusic() }, commandParams())
        commands.addView(makeButton("حفظ") { saveWorld() }, commandParams())
        commands.addView(makeButton("استعادة") { restoreWorld() }, commandParams())

        val commandScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(commands, HorizontalScrollView.LayoutParams(
                HorizontalScrollView.LayoutParams.WRAP_CONTENT,
                HorizontalScrollView.LayoutParams.WRAP_CONTENT
            ))
        }
        // Keep cancellation reachable even when the command strip is scrolled.
        val commandRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(commandScroll, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            addView(makeButton("إلغاء") {
                togglePalette(0)
                surface.cancelCommandMode()
            }, commandParams())
        }
        controls.addView(commandRow, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(trainingPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(buildingPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(workerPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(economyPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        return controls
    }

    private fun refreshWorkerStatusDisplay() {
        val workerStatus = workerStatusView ?: return
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val workers = snapshot.optJSONArray("worker_instances")
            val selectedId = selectedUnitId
            if (selectedId == null) {
                var idleWorkers = 0
                var assignedWorkers = 0
                if (workers != null) {
                    for (index in 0 until workers.length()) {
                        val worker = workers.optJSONObject(index) ?: continue
                        if (!worker.optBoolean("is_harvester", false)) continue
                        if (worker.optBoolean("assigned", false)) assignedWorkers++
                        else idleWorkers++
                    }
                }
                workerStatus.text =
                    "عمال الإنتاج: $idleWorkers متاحون • $assignedWorkers قيد العمل. حدد عاملاً لعرض التفاصيل."
                return
            }

            var selectedWorker: org.json.JSONObject? = null
            if (workers != null) {
                for (index in 0 until workers.length()) {
                    val worker = workers.optJSONObject(index) ?: continue
                    if (worker.optLong("instance_id", -1L) == selectedId) {
                        selectedWorker = worker
                        break
                    }
                }
            }
            val worker = selectedWorker
            if (worker == null || !worker.optBoolean("is_harvester", false)) {
                workerStatus.text = "الوحدة المحددة #$selectedId ليست عاملاً مخصصاً للإنتاج."
                return
            }

            val jobs = snapshot.optJSONArray("worker_production_jobs")
            var selectedJob: org.json.JSONObject? = null
            if (jobs != null) {
                for (index in 0 until jobs.length()) {
                    val job = jobs.optJSONObject(index) ?: continue
                    if (job.optLong("worker_instance_id", -1L) == selectedId) {
                        selectedJob = job
                        break
                    }
                }
            }
            val job = selectedJob
            if (job == null) {
                workerStatus.text = "العامل #$selectedId جاهز لإسناد مهمة إنتاج."
            } else {
                val resource = when (job.optString("resource").lowercase()) {
                    "gold" -> "ذهب"
                    "cash" -> "نقد"
                    "wood" -> "خشب"
                    "oil" -> "نفط"
                    "steel" -> "فولاذ"
                    else -> job.optString("resource", "موارد")
                }
                val remaining = job.optLong("remaining_seconds", 0L).coerceAtLeast(0L)
                val hours = remaining / 3600L
                val minutes = (remaining % 3600L) / 60L
                val seconds = remaining % 60L
                val timeLabel = when {
                    hours > 0L -> "$hours س $minutes د"
                    minutes > 0L -> "$minutes د $seconds ث"
                    else -> "$seconds ث"
                }
                val progress = if (job.optBoolean("ready", false)) {
                    "جاهز للاستلام"
                } else {
                    "المتبقي: $timeLabel"
                }
                workerStatus.text =
                    "العامل #$selectedId • الإنتاج: +${job.optLong("amount", 0L)} $resource • $progress"
            }
        } catch (error: Exception) {
            workerStatus.text = error.message ?: "تعذر تحديث حالة إنتاج العمال"
        }
    }

    private fun showInventoryDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val catalog = org.json.JSONObject(surface.catalogJson())
            val inventory = snapshot.optJSONObject("inventory")
            val names = snapshot.optJSONObject("inventory_item_names")
            val playerCash = snapshot.optJSONObject("resources")?.optLong("cash", 0L) ?: 0L
            val definitions = LinkedHashMap<Long, org.json.JSONObject>()
            catalog.optJSONArray("inventory_items")?.let { items ->
                for (index in 0 until items.length()) {
                    val definition = items.optJSONObject(index) ?: continue
                    val id = definition.optLong("id", -1L)
                    if (id > 0L) definitions[id] = definition
                }
            }

            val ownedIds = ArrayList<Long>()
            if (inventory != null) {
                val keys = inventory.keys()
                while (keys.hasNext()) keys.next().toLongOrNull()?.let(ownedIds::add)
            }
            val storeIds = definitions.entries
                .filter { it.value.optLong("cash_price", 0L) > 0L }
                .map { it.key }
            val allIds = (ownedIds + storeIds).distinct().sorted()
            val totalQuantity = ownedIds.sumOf { itemId ->
                inventory?.optLong(itemId.toString(), 0L)?.coerceAtLeast(0L) ?: 0L
            }
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()

            val summary = TextView(this).apply {
                text = "المملوك: ${ownedIds.size} أنواع ($totalQuantity قطعة)  •  النقد: $playerCash"
                textSize = 13f
                setTextColor(0xFFE3D2A8.toInt())
                setPadding(dp(12), dp(9), dp(12), dp(9))
                setBackgroundColor(0xFF172838.toInt())
            }
            val resultCount = TextView(this).apply {
                textSize = 11f
                setTextColor(0xFFB6C4D1.toInt())
                setPadding(dp(2), dp(6), dp(2), dp(6))
            }
            val storeOnlyToggle = CheckBox(this).apply {
                text = "عرض العناصر المملوكة فقط"
                textSize = 12f
                setTextColor(0xFFD5E0EA.toInt())
                isChecked = false
            }
            val search = EditText(this).apply {
                hint = "ابحث باسم العنصر أو رقمه"
                textSize = 13f
                singleLine = true
                setTextColor(0xFFE8F0F7.toInt())
                setHintTextColor(0xFF91A2B3.toInt())
                setPadding(dp(12), dp(8), dp(12), dp(8))
                setBackgroundColor(0xFF1B2D3D.toInt())
            }
            val itemsContainer = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(4), 0, dp(4))
            }
            val scroll = ScrollView(this).apply {
                isFillViewport = true
                isVerticalScrollBarEnabled = true
                addView(itemsContainer, ScrollView.LayoutParams(
                    ScrollView.LayoutParams.MATCH_PARENT,
                    ScrollView.LayoutParams.WRAP_CONTENT
                ))
            }
            var invDialog: AlertDialog? = null

            fun renderItems(rawQuery: String) {
                val query = rawQuery.trim()
                val onlyOwned = storeOnlyToggle.isChecked
                val candidateIds = if (onlyOwned) ownedIds.sorted() else allIds
                val visibleIds = candidateIds.filter { itemId ->
                    val key = itemId.toString()
                    val name = definitions[itemId]?.optString("name")?.takeIf { it.isNotBlank() }
                        ?: names?.optString(key)?.takeIf { it.isNotBlank() }
                        ?: "عنصر $itemId"
                    val description = definitions[itemId]?.optString("description").orEmpty()
                    query.isBlank()
                        || name.contains(query, ignoreCase = true)
                        || key.contains(query, ignoreCase = true)
                        || description.contains(query, ignoreCase = true)
                }.take(80)
                resultCount.text = "عرض ${visibleIds.size} من أصل ${candidateIds.size} عنصر"
                itemsContainer.removeAllViews()

                if (visibleIds.isEmpty()) {
                    itemsContainer.addView(TextView(this).apply {
                        text = if (onlyOwned && ownedIds.isEmpty()) {
                            "المخزون فارغ حالياً. يمكنك شراء العناصر من المتجر بالنقد."
                        } else {
                            "لا توجد عناصر تطابق بحثك."
                        }
                        textSize = 14f
                        setTextColor(0xFFCAD5DF.toInt())
                        gravity = Gravity.CENTER
                        setPadding(dp(18), dp(28), dp(18), dp(28))
                    })
                    return
                }

                visibleIds.forEach { itemId ->
                    val key = itemId.toString()
                    val definition = definitions[itemId]
                    val name = definition?.optString("name")?.takeIf { it.isNotBlank() }
                        ?: names?.optString(key)?.takeIf { it.isNotBlank() }
                        ?: "عنصر $itemId"
                    val description = definition?.optString("description")
                        ?.takeIf { it.isNotBlank() }.orEmpty()
                    val cashPrice = definition?.optLong("cash_price", 0L) ?: 0L
                    val quantity = inventory?.optLong(key, 0L) ?: 0L

                    val card = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(dp(11), dp(9), dp(11), dp(9))
                        setBackgroundColor(0xFF172838.toInt())
                    }
                    val header = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                    }
                    val nameView = TextView(this).apply {
                        text = name
                        textSize = 14f
                        setTextColor(0xFFE8F0F7.toInt())
                        setTypeface(typeface, android.graphics.Typeface.BOLD)
                        maxLines = 2
                    }
                    header.addView(nameView, LinearLayout.LayoutParams(
                        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
                    ))
                    val quantityView = TextView(this).apply {
                        text = "× $quantity"
                        textSize = 13f
                        setTextColor(0xFFFFE6A6.toInt())
                        setPadding(dp(9), dp(5), dp(9), dp(5))
                        setBackgroundColor(0xFF263B4D.toInt())
                        textDirection = View.TEXT_DIRECTION_LTR
                    }
                    header.addView(quantityView, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ))
                    card.addView(header)

                    val metadata = buildString {
                        append("ID: $itemId")
                        if (cashPrice > 0L) append("  •  السعر: $cashPrice نقد")
                    }
                    card.addView(TextView(this).apply {
                        text = metadata
                        textSize = 10f
                        setTextColor(0xFF9EAFBE.toInt())
                        setPadding(0, dp(5), 0, 0)
                        textDirection = View.TEXT_DIRECTION_LOCALE
                    })
                    if (description.isNotBlank()) {
                        card.addView(TextView(this).apply {
                            text = description
                            textSize = 12f
                            setTextColor(0xFFCAD5DF.toInt())
                            setPadding(0, dp(4), 0, 0)
                            maxLines = 3
                        })
                    }
                    if (cashPrice > 0L) {
                        card.addView(makeButton("شراء ×1 ($cashPrice نقد)") {
                            try {
                                surface.buyInventoryItem(itemId, 1)
                                status.text = "تم شراء $name مقابل $cashPrice نقد"
                                audio.play("collect.mp3")
                                requestAutomaticSave()
                                invDialog?.dismiss()
                                showInventoryDialog()
                            } catch (error: Exception) {
                                status.text = error.message ?: "تعذر شراء العنصر"
                            }
                        }, LinearLayout.LayoutParams(
                            LinearLayout.LayoutParams.WRAP_CONTENT,
                            LinearLayout.LayoutParams.WRAP_CONTENT
                        ).apply {
                            topMargin = dp(6)
                        })
                    }
                    itemsContainer.addView(card, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        bottomMargin = dp(7)
                    })
                }
            }

            storeOnlyToggle.setOnCheckedChangeListener { _, _ ->
                renderItems(search.text?.toString().orEmpty())
                scroll.scrollTo(0, 0)
            }
            search.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(
                    text: CharSequence?, start: Int, count: Int, after: Int
                ) = Unit

                override fun onTextChanged(
                    text: CharSequence?, start: Int, before: Int, count: Int
                ) {
                    renderItems(text?.toString().orEmpty())
                    scroll.scrollTo(0, 0)
                }

                override fun afterTextChanged(text: Editable?) = Unit
            })
            renderItems("")

            val content = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(6), dp(12), dp(2))
                addView(summary, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ))
                addView(storeOnlyToggle)
                addView(search, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    topMargin = dp(6)
                })
                addView(resultCount)
                addView(scroll, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    (resources.displayMetrics.heightPixels * 0.45f).toInt()
                        .coerceAtLeast(dp(120))
                ))
            }

            invDialog = AlertDialog.Builder(this)
                .setTitle("المخزون ومتجر العناصر")
                .setView(content)
                .setPositiveButton("إغلاق", null)
                .create()
            invDialog?.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر فتح المخزون"
        }
    }

    private fun showBuildingStatusDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val catalog = org.json.JSONObject(surface.catalogJson())
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            fun formatDuration(totalSeconds: Long): String {
                val seconds = totalSeconds.coerceAtLeast(0L)
                val hours = seconds / 3600L
                val minutes = (seconds % 3600L) / 60L
                val remainder = seconds % 60L
                return when {
                    hours > 0L -> hours.toString() + " س " + minutes + " د"
                    minutes > 0L -> minutes.toString() + " د " + remainder + " ث"
                    else -> remainder.toString() + " ث"
                }
            }
            fun resourceName(code: String): String = when (code.lowercase()) {
                "gold" -> "ذهب"
                "cash" -> "نقد"
                "wood" -> "خشب"
                "oil" -> "نفط"
                "steel" -> "فولاذ"
                else -> code.ifBlank { "موارد" }
            }
            fun normalizedSpriteKey(value: String): String =
                value.removePrefix("sprites/").removeSuffix(".swf")

            val buildingNamesBySprite = HashMap<String, String>()
            catalog.optJSONArray("buildings")?.let { buildings ->
                for (index in 0 until buildings.length()) {
                    val building = buildings.optJSONObject(index) ?: continue
                    val key = normalizedSpriteKey(building.optString("sprite_key"))
                    val name = building.optString("name")
                    if (key.isNotBlank() && name.isNotBlank()) buildingNamesBySprite[key] = name
                }
            }
            val spriteByInstance = HashMap<Long, String>()
            snapshot.optJSONArray("items")?.let { items ->
                for (index in 0 until items.length()) {
                    val item = items.optJSONObject(index) ?: continue
                    val instanceId = item.optLong("instance_id", -1L)
                    val spriteKey = item.optString("sprite_key")
                    if (instanceId > 0L && spriteKey.isNotBlank()) {
                        spriteByInstance[instanceId] = normalizedSpriteKey(spriteKey)
                    }
                }
            }
            fun buildingName(instanceId: Long): String {
                val sprite = spriteByInstance[instanceId]
                return sprite?.let { buildingNamesBySprite[it] }
                    ?: ("مبنى #" + instanceId)
            }

            val constructing = snapshot.optJSONArray("constructing_buildings")
            val collections = snapshot.optJSONArray("collection_status")
            val constructionCount = constructing?.length() ?: 0
            val readyCount = if (collections == null) 0 else {
                (0 until collections.length()).count { index ->
                    collections.optJSONObject(index)?.optBoolean("ready", false) == true
                }
            }
            val content = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(6), dp(12), dp(4))
            }
            content.addView(TextView(this).apply {
                text = "قيد الإنشاء: " + constructionCount + "  •  جاهز للتحصيل: " + readyCount
                textSize = 13f
                setTextColor(0xFFE3D2A8.toInt())
                setPadding(dp(12), dp(9), dp(12), dp(9))
                setBackgroundColor(0xFF172838.toInt())
            }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            val entries = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(8), 0, dp(4))
            }
            var statusDialog: AlertDialog? = null
            fun addSectionTitle(label: String) {
                entries.addView(TextView(this).apply {
                    text = label
                    textSize = 14f
                    setTextColor(0xFFE8F0F7.toInt())
                    setTypeface(typeface, android.graphics.Typeface.BOLD)
                    setPadding(dp(3), dp(8), dp(3), dp(6))
                })
            }
            fun addStatusCard(title: String, detail: String, state: String, ready: Boolean) {
                val card = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(dp(11), dp(9), dp(11), dp(9))
                    background = android.graphics.drawable.GradientDrawable().apply {
                        shape = android.graphics.drawable.GradientDrawable.RECTANGLE
                        cornerRadius = dp(9).toFloat()
                        setColor(0xFF192A39.toInt())
                        setStroke(dp(1), if (ready) 0xFF36574C.toInt() else 0xFF334354.toInt())
                    }
                }
                card.addView(TextView(this).apply {
                    text = title
                    textSize = 13f
                    setTextColor(0xFFE8F0F7.toInt())
                    setTypeface(typeface, android.graphics.Typeface.BOLD)
                })
                card.addView(TextView(this).apply {
                    text = detail
                    textSize = 11f
                    setTextColor(0xFFC4D0DB.toInt())
                    setPadding(0, dp(4), 0, dp(4))
                    maxLines = 3
                })
                card.addView(TextView(this).apply {
                    text = state
                    textSize = 11f
                    setTextColor(if (ready) 0xFFA9D0B9.toInt() else 0xFFE3C7A8.toInt())
                    gravity = Gravity.END
                })
                if (ready) {
                    card.isClickable = true
                    card.isFocusable = true
                    card.setOnClickListener {
                        surface.setCollectMode()
                        statusDialog?.dismiss()
                    }
                }
                entries.addView(card, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    bottomMargin = dp(7)
                })
            }

            addSectionTitle("المباني قيد الإنشاء")
            if (constructionCount == 0) {
                entries.addView(TextView(this).apply {
                    text = "لا توجد مبانٍ قيد الإنشاء حالياً."
                    textSize = 12f
                    setTextColor(0xFFB6C4D1.toInt())
                    setPadding(dp(8), dp(4), dp(8), dp(8))
                })
            } else {
                for (index in (0 until constructionCount).sortedBy { constructionIndex ->
                    constructing?.optJSONObject(constructionIndex)?.optLong("remaining_seconds")
                        ?: Long.MAX_VALUE
                }) {
                    val item = constructing?.optJSONObject(index) ?: continue
                    val instanceId = item.optLong("instance_id", -1L)
                    val remaining = item.optLong("remaining_seconds", 0L)
                    val total = item.optLong("total_seconds", 0L)
                    val elapsed = (total - remaining).coerceAtLeast(0L)
                    val progress = if (total > 0L) {
                        ((elapsed * 100L) / total).coerceIn(0L, 100L)
                    } else {
                        0L
                    }
                    addStatusCard(
                        buildingName(instanceId),
                        "المبنى #" + instanceId + "  •  المدة الأصلية: " + formatDuration(total),
                        "المتبقي: " + formatDuration(remaining) + "  •  التقدم: " + progress + "%",
                        false
                    )
                }
            }

            addSectionTitle("المباني المنتجة والتحصيل")
            val collectionCount = collections?.length() ?: 0
            if (collectionCount == 0) {
                entries.addView(TextView(this).apply {
                    text = "لا توجد مبانٍ منتجة تعرض حالة التحصيل حالياً."
                    textSize = 12f
                    setTextColor(0xFFB6C4D1.toInt())
                    setPadding(dp(8), dp(4), dp(8), dp(8))
                })
            } else {
                for (index in (0 until collectionCount).sortedWith(
                    compareByDescending<Int> { collectionIndex ->
                        collections?.optJSONObject(collectionIndex)?.optBoolean("ready", false) ?: false
                    }.thenBy { collectionIndex ->
                        collections?.optJSONObject(collectionIndex)?.optLong("remaining_seconds")
                            ?: Long.MAX_VALUE
                    }
                )) {
                    val item = collections?.optJSONObject(index) ?: continue
                    val instanceId = item.optLong("instance_id", -1L)
                    val amount = item.optLong("amount", 0L)
                    val resource = resourceName(item.optString("resource"))
                    val remaining = item.optLong("remaining_seconds", 0L)
                    val ready = item.optBoolean("ready", false)
                    val remainingCollectionsValue = item.opt("remaining_collections")
                    val usesText = if (
                        remainingCollectionsValue == null ||
                        remainingCollectionsValue == org.json.JSONObject.NULL
                    ) {
                        "عدد مرات التحصيل غير محدود"
                    } else {
                        "مرات التحصيل المتبقية: " + item.optInt("remaining_collections")
                    }
                    val state = when {
                        ready -> "جاهز للتحصيل"
                        item.optInt("remaining_collections", -1) == 0 -> "اكتملت مرات التحصيل"
                        else -> "المتبقي: " + formatDuration(remaining)
                    }
                    addStatusCard(
                        buildingName(instanceId),
                        "إنتاج: +" + amount + " " + resource + "  •  المبنى #" + instanceId +
                            "\n" + usesText,
                        state,
                        ready
                    )
                }
            }

            val scroll = ScrollView(this).apply {
                isFillViewport = true
                addView(entries, ScrollView.LayoutParams(
                    ScrollView.LayoutParams.MATCH_PARENT,
                    ScrollView.LayoutParams.WRAP_CONTENT
                ))
            }
            content.addView(scroll, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.5f).toInt().coerceAtLeast(dp(140))
            ))
            statusDialog = AlertDialog.Builder(this)
                .setTitle("متابعة المباني والإنتاج")
                .setView(content)
                .setPositiveButton("تحديث") { _, _ -> showBuildingStatusDialog() }
                .setNegativeButton("إغلاق", null)
                .create()
            statusDialog?.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تحميل متابعة المباني"
        }
    }

    private fun showUpgradeDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val options = snapshot.optJSONArray("upgrade_options")
            if (options == null || options.length() == 0) {
                AlertDialog.Builder(this)
                    .setTitle("ترقيات المباني")
                    .setMessage("لا توجد ترقيات متاحة للمباني المكتملة حالياً.")
                    .setPositiveButton("إغلاق", null)
                    .show()
                return
            }
            val inventoryNames = snapshot.optJSONObject("inventory_item_names")
            val labels = ArrayList<String>(options.length())
            val ready = BooleanArray(options.length())
            val sourceIds = LongArray(options.length())
            for (index in 0 until options.length()) {
                val option = options.getJSONObject(index)
                val sourceId = option.optLong("source_instance_id")
                val targetName = option.optString("target_name", "ترقية")
                val targetLevel = option.optInt("target_min_level", 1)
                val buildSeconds = option.optLong("target_build_time_seconds", 0L)
                sourceIds[index] = sourceId
                val unlocked = option.optBoolean("unlocked", false)
                val affordable = option.optBoolean("can_afford", false)
                val hasItems = option.optBoolean("has_required_inventory", false)
                val workerBusy = option.optBoolean("worker_assigned_to_source", false)
                val state = when {
                    !unlocked -> "مستوى اللاعب غير كافٍ"
                    !affordable -> "موارد غير كافية"
                    !hasItems -> "عناصر المخزون ناقصة"
                    workerBusy -> "عامل الإنتاج ما زال مرتبطاً بالمبنى"
                    else -> "جاهز للترقية"
                }
                ready[index] = unlocked && affordable && hasItems && !workerBusy
                val cost = option.optJSONObject("target_cost")
                val costText = cost?.let {
                    listOf(
                        "ذهب" to it.optLong("gold"),
                        "نقد" to it.optLong("cash"),
                        "خشب" to it.optLong("wood"),
                        "نفط" to it.optLong("oil"),
                        "فولاذ" to it.optLong("steel")
                    ).filter { pair -> pair.second > 0L }
                        .joinToString("، ") { pair -> "${pair.first} ${pair.second}" }
                }.orEmpty()
                val required = option.optJSONObject("required_inventory_items")
                val requiredText = if (required == null || required.length() == 0) {
                    "لا توجد عناصر إضافية"
                } else {
                    val keys = required.keys()
                    val entries = ArrayList<String>()
                    while (keys.hasNext()) {
                        val itemId = keys.next()
                        val name = inventoryNames?.optString(itemId)?.takeIf { it.isNotBlank() }
                            ?: "عنصر $itemId"
                        entries.add("$name ×${required.optInt(itemId)}")
                    }
                    entries.joinToString("، ")
                }
                val durationText = if (buildSeconds > 0L) {
                    val hours = buildSeconds / 3_600L
                    val minutes = (buildSeconds % 3_600L) / 60L
                    val seconds = buildSeconds % 60L
                    listOfNotNull(
                        hours.takeIf { it > 0 }?.let { "$it ساعة" },
                        minutes.takeIf { it > 0 }?.let { "$it دقيقة" },
                        seconds.takeIf { it > 0 }?.let { "$it ثانية" }
                    ).joinToString(" ")
                } else {
                    "فورية"
                }
                labels.add(
                    "مبنى #$sourceId → $targetName\n" +
                        "المستوى المطلوب: $targetLevel\n" +
                        "مدة الإنشاء: $durationText\n" +
                        "التكلفة: ${costText.ifBlank { "بدون موارد" }}\n" +
                        "المتطلبات: $requiredText\n" +
                        "الحالة: $state"
                )
            }
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            val content = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(6), dp(12), dp(2))
            }
            val readyCount = ready.count { it }
            val upgradeSearch = EditText(this).apply {
                hint = "ابحث عن مبنى أو شرط أو مورد"
                textSize = 12f
                singleLine = true
                setTextColor(0xFFE8F0F7.toInt())
                setHintTextColor(0xFF91A2B3.toInt())
                setPadding(dp(12), dp(8), dp(12), dp(8))
                setBackgroundColor(0xFF1B2D3D.toInt())
            }
            val upgradeResultCount = TextView(this).apply {
                textSize = 11f
                setTextColor(0xFFB6C4D1.toInt())
                setPadding(dp(2), dp(6), dp(2), dp(6))
            }
            content.addView(TextView(this).apply {
                text = "الترقيات الجاهزة: " + readyCount + " من " + options.length()
                textSize = 13f
                setTextColor(0xFFE3D2A8.toInt())
                setPadding(dp(12), dp(9), dp(12), dp(9))
                setBackgroundColor(0xFF172838.toInt())
            }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))

            val cards = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(8), 0, dp(4))
            }
            val cardEntries = ArrayList<Pair<String, LinearLayout>>(labels.size)
            var dialog: AlertDialog? = null
            labels.forEachIndexed { index, label ->
                val lines = label.split("\n")
                val title = lines.firstOrNull().orEmpty()
                val state = lines.firstOrNull { it.startsWith("الحالة:") }
                    ?.removePrefix("الحالة:")?.trim().orEmpty()
                val details = lines.drop(1)
                    .filterNot { it.startsWith("الحالة:") }
                    .joinToString("\n")
                val canUpgrade = ready[index]
                val card = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    background = android.graphics.drawable.GradientDrawable().apply {
                        shape = android.graphics.drawable.GradientDrawable.RECTANGLE
                        cornerRadius = dp(10).toFloat()
                        setColor(if (canUpgrade) 0xFF1B302E.toInt() else 0xFF1B2A38.toInt())
                        setStroke(dp(1), if (canUpgrade) 0xFF36574C.toInt() else 0xFF334354.toInt())
                    }
                    isClickable = true
                    isFocusable = true
                }
                val header = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                }
                header.addView(TextView(this).apply {
                    text = title
                    textSize = 14f
                    setTextColor(0xFFE8F0F7.toInt())
                    setTypeface(typeface, android.graphics.Typeface.BOLD)
                    maxLines = 2
                }, LinearLayout.LayoutParams(
                    0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
                ))
                header.addView(TextView(this).apply {
                    text = if (canUpgrade) "جاهزة" else "غير متاحة"
                    textSize = 10f
                    setTextColor(if (canUpgrade) 0xFFA9D0B9.toInt() else 0xFFD1B7A5.toInt())
                    setPadding(dp(8), dp(5), dp(8), dp(5))
                    setBackgroundColor(if (canUpgrade) 0xFF29483D.toInt() else 0xFF403A35.toInt())
                })
                card.addView(header)
                card.addView(TextView(this).apply {
                    text = details
                    textSize = 12f
                    setTextColor(0xFFC4D0DB.toInt())
                    setPadding(0, dp(8), 0, dp(7))
                    maxLines = 5
                })
                card.addView(TextView(this).apply {
                    text = if (canUpgrade) "اضغط لبدء الترقية" else state
                    textSize = 11f
                    setTextColor(if (canUpgrade) 0xFFA9D0B9.toInt() else 0xFFD1B7A5.toInt())
                    gravity = Gravity.END
                })
                card.setOnClickListener {
                    if (!canUpgrade) {
                        status.text = "لا يمكن تنفيذ هذه الترقية: " + state
                    } else {
                        AlertDialog.Builder(this)
                            .setTitle("تأكيد الترقية")
                            .setMessage(
                                "سيتم خصم الموارد والعناصر المطلوبة وبدء الترقية بعد التأكيد.\n\n" +
                                    label
                            )
                            .setPositiveButton("تأكيد الترقية") { _, _ ->
                                try {
                                    val targetId = surface.upgradeBuilding(sourceIds[index])
                                    status.text = "بدأت ترقية المبنى إلى " + targetId
                                    requestAutomaticSave()
                                    refreshWorkerStatusDisplay()
                                    audio.play("construcc.mp3")
                                    dialog?.dismiss()
                                } catch (error: Exception) {
                                    status.text = error.message ?: "تعذر تنفيذ الترقية"
                                }
                            }
                            .setNegativeButton("رجوع", null)
                            .show()
                    }
                }
                cardEntries.add(label to card)
                cards.addView(card, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    bottomMargin = dp(8)
                })
            }

            val scroll = ScrollView(this).apply {
                isFillViewport = true
                addView(cards, ScrollView.LayoutParams(
                    ScrollView.LayoutParams.MATCH_PARENT,
                    ScrollView.LayoutParams.WRAP_CONTENT
                ))
            }
            fun renderUpgradeCards(rawQuery: String) {
                val query = rawQuery.trim()
                var visibleCount = 0
                cardEntries.forEach { entry ->
                    val visible = query.isBlank() || entry.first.contains(query, ignoreCase = true)
                    entry.second.visibility = if (visible) View.VISIBLE else View.GONE
                    if (visible) visibleCount++
                }
                upgradeResultCount.text = if (query.isBlank()) {
                    "عرض جميع الترقيات: " + visibleCount
                } else {
                    "نتائج البحث: " + visibleCount
                }
            }
            upgradeSearch.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(
                    text: CharSequence?, start: Int, count: Int, after: Int
                ) = Unit

                override fun onTextChanged(
                    text: CharSequence?, start: Int, before: Int, count: Int
                ) {
                    renderUpgradeCards(text?.toString().orEmpty())
                    scroll.scrollTo(0, 0)
                }

                override fun afterTextChanged(text: Editable?) = Unit
            })
            renderUpgradeCards("")
            content.addView(upgradeSearch, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(9)
            })
            content.addView(upgradeResultCount)
            content.addView(scroll, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.48f).toInt()
                    .coerceAtLeast(dp(120))
            ))

            dialog = AlertDialog.Builder(this)
                .setTitle("ترقيات المباني")
                .setView(content)
                .setNegativeButton("إغلاق", null)
                .create()
            dialog?.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تحميل ترقيات المباني"
        }
    }

    private fun formatResourceCost(cost: org.json.JSONObject?): String {
        if (cost == null) return "غير محددة"
        val values = listOf(
            "ذهب" to cost.optLong("gold"),
            "نقد" to cost.optLong("cash"),
            "خشب" to cost.optLong("wood"),
            "نفط" to cost.optLong("oil"),
            "فولاذ" to cost.optLong("steel")
        ).filter { it.second > 0L }
        return values.takeIf { it.isNotEmpty() }
            ?.joinToString("، ") { "${it.first} ${it.second}" }
            ?: "مجاني"
    }

    private fun paletteButton(
        label: String,
        originalUiAsset: String,
        spriteKey: String,
        details: String? = null,
        action: () -> Unit
    ): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER
        setPadding((3 * uiScale).toInt(), (2 * uiScale).toInt(), (3 * uiScale).toInt(), (2 * uiScale).toInt())
        val thumbnail = ImageView(this@MainActivity).apply {
            NativeUiAssets.spriteThumbnail(this@MainActivity, spriteKey)?.let {
                setImageDrawable(it)
            }
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = label
            setBackgroundColor(0x550B1724)
        }
        addView(thumbnail, LinearLayout.LayoutParams(
            (100 * resources.displayMetrics.density * uiScale).toInt(),
            (58 * resources.displayMetrics.density * uiScale).toInt()
        ))
        if (!details.isNullOrBlank()) {
            addView(TextView(this@MainActivity).apply {
                text = details
                textSize = 11f * uiScale
                gravity = Gravity.CENTER
                setTextColor(0xFFD5E0EA.toInt())
                setPadding((3 * uiScale).toInt(), (2 * uiScale).toInt(), (3 * uiScale).toInt(), (2 * uiScale).toInt())
                maxLines = 2
            }, LinearLayout.LayoutParams(
                (104 * resources.displayMetrics.density * uiScale).toInt(),
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
        }
        addView(makeButton(label, originalUiAsset, action), LinearLayout.LayoutParams(
            (104 * resources.displayMetrics.density * uiScale).toInt(),
            LinearLayout.LayoutParams.WRAP_CONTENT
        ))
    }

    private fun makeButton(
        label: String,
        originalUiAsset: String? = null,
        action: () -> Unit
    ): Button = Button(this).apply {
        text = label
        textSize = 12f * uiScale
        isAllCaps = false
        minHeight = (48 * resources.displayMetrics.density * uiScale).toInt()
        minWidth = (64 * resources.displayMetrics.density * uiScale).toInt()
        setPadding((4 * uiScale).toInt(), (3 * uiScale).toInt(), (4 * uiScale).toInt(), (3 * uiScale).toInt())
        originalUiAsset?.let { path ->
            NativeUiAssets.drawable(this@MainActivity, path)?.let { background = it }
        }
        setOnClickListener {
            audio.play("click1.mp3")
            action()
        }
    }

    private fun commandParams() = LinearLayout.LayoutParams(
        (80 * resources.displayMetrics.density * uiScale).toInt(),
        LinearLayout.LayoutParams.WRAP_CONTENT
    ).apply {
        marginStart = 2
        marginEnd = 2
    }

    private fun weightedParams() = LinearLayout.LayoutParams(
        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
    ).apply {
        marginStart = 2
        marginEnd = 2
    }

    private var trainingPaletteTimedCheckBox: CheckBox? = null

    private fun trainUnit(definitionId: Long, unitLabel: String) {
        try {
            while (nextSpawnCell < spawnCells.size) {
                val (x, y) = spawnCells[nextSpawnCell++]
                try {
                    val created = surface.spawnUnit(definitionId, x, y, 1)
                    selectedUnitId = created
                    status.text = "تم تدريب $unitLabel #$created"
                    requestAutomaticSave()
                    audio.play("101_imready.mp3")
                    return
                } catch (error: NativeGameCommandException) {
                    if (error.nativeStatus == -3 || error.nativeStatus == -2) continue
                    status.text = if (error.nativeStatus == -21
                        || error.nativeStatus == -22
                        || error.nativeStatus == -23
                    ) {
                        error.reason
                    } else {
                        error.message ?: "تعذر تدريب الوحدة"
                    }
                    return
                }
            }
            status.text = "لا توجد خلية تدريب خالية"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تدريب الوحدة"
        }
    }

    private fun enqueueUnitTraining(definitionId: Long, unitLabel: String) {
        try {
            while (nextSpawnCell < spawnCells.size) {
                val (x, y) = spawnCells[nextSpawnCell++]
                try {
                    val queueId = surface.enqueueTraining(definitionId, x, y, 1)
                    status.text = "تمت إضافة $unitLabel إلى طابور التدريب (#$queueId)"
                    requestAutomaticSave()
                    audio.play("101_imready.mp3")
                    return
                } catch (error: NativeGameCommandException) {
                    if (error.nativeStatus == -3 || error.nativeStatus == -2) continue
                    status.text = error.reason
                    return
                }
            }
            status.text = "لا توجد خلية تدريب خالية"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر جدولة التدريب"
        }
    }

    private fun collectAllReadyResources() {
        try {
            val collected = surface.collectAllReady()
            if (collected > 0) {
                status.text = "تم تحصيل الموارد من $collected مبانٍ/عمال جاهزين"
                audio.play("collect.mp3")
                requestAutomaticSave()
            } else {
                status.text = "لا توجد مبانٍ أو مهام عمال جاهزة للتحصيل الآن"
            }
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر التحصيل الجماعي للموارد"
        }
    }

    private fun finishActiveCampaign() {
        try {
            val rewarded = surface.finishCampaign()
            status.text = if (rewarded) {
                "انتصر جيشك! تم استلام مكافآت الحملة واستعادة الإمبراطورية"
            } else {
                "تمت العودة إلى إمبراطوريتك بأمان"
            }
            if (rewarded) audio.play("collect.mp3")
            requestAutomaticSave()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر إنهاء الحملة"
        }
    }

    private fun showTrainingQueueDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val queue = snapshot.optJSONArray("training_queue")
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            val container = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(14), dp(8), dp(14), dp(8))
            }
            var dialog: AlertDialog? = null
            if (queue == null || queue.length() == 0) {
                container.addView(TextView(this).apply {
                    text = "طابور التدريب فارغ حالياً. فعّل خيار 'تدريب مؤقت في الطابور' لجدولة الوحدات."
                    textSize = 13f
                    setTextColor(0xFFCAD5DF.toInt())
                })
            } else {
                for (i in 0 until queue.length()) {
                    val item = queue.optJSONObject(i) ?: continue
                    val queueId = item.optLong("queue_id", -1L)
                    val name = item.optString("name", "وحدة")
                    val remaining = item.optLong("remaining_seconds", 0L)
                    val card = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(10), dp(8), dp(10), dp(8))
                        setBackgroundColor(0xFF172838.toInt())
                    }
                    card.addView(TextView(this).apply {
                        text = "$name  •  المتبقي ${remaining}ث"
                        textSize = 13f
                        setTextColor(0xFFE8F0F7.toInt())
                    }, LinearLayout.LayoutParams(
                        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
                    ))
                    card.addView(makeButton("إلغاء واسترداد") {
                        try {
                            surface.cancelTraining(queueId)
                            status.text = "تم إلغاء تدريب $name واسترداد الموارد"
                            requestAutomaticSave()
                            dialog?.dismiss()
                            showTrainingQueueDialog()
                        } catch (error: Exception) {
                            status.text = error.message ?: "تعذر إلغاء التدريب"
                        }
                    })
                    container.addView(card, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        bottomMargin = dp(6)
                    })
                }
            }
            dialog = AlertDialog.Builder(this)
                .setTitle("طابور التدريب")
                .setView(ScrollView(this).apply { addView(container) })
                .setPositiveButton("تحديث") { _, _ -> showTrainingQueueDialog() }
                .setNegativeButton("إغلاق", null)
                .create()
            dialog.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر فتح طابور التدريب"
        }
    }

    private fun maybeShowOfflineSummaryDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val summary = snapshot.optJSONObject("offline_summary") ?: return
            val elapsed = summary.optLong("elapsed_seconds", 0L)
            val constructions = summary.optInt("completed_constructions", 0)
            val training = summary.optInt("completed_training", 0)
            val completedResearch = summary.optString("completed_research")
                .takeIf { it.isNotBlank() && it != "null" }

            var readyCollections = 0
            snapshot.optJSONArray("collection_status")?.let { arr ->
                for (i in 0 until arr.length()) {
                    if (arr.optJSONObject(i)?.optBoolean("ready", false) == true) {
                        readyCollections++
                    }
                }
            }
            var readyWorkerJobs = 0
            snapshot.optJSONArray("worker_production_jobs")?.let { arr ->
                for (i in 0 until arr.length()) {
                    if (arr.optJSONObject(i)?.optBoolean("ready", false) == true) {
                        readyWorkerJobs++
                    }
                }
            }
            val totalReady = readyCollections + readyWorkerJobs
            if (elapsed < 60L && constructions == 0 && training == 0 &&
                completedResearch == null && totalReady == 0
            ) {
                return
            }

            val hours = elapsed / 3600L
            val minutes = (elapsed % 3600L) / 60L
            val seconds = elapsed % 60L
            val durationLabel = when {
                hours > 0L -> "${hours}س ${minutes}د"
                minutes > 0L -> "${minutes}د ${seconds}ث"
                else -> "${seconds}ث"
            }

            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            val container = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(14), dp(10), dp(14), dp(8))
            }
            NativeUiAssets.drawable(this, "help_island_image.jpg")?.let { art ->
                container.addView(ImageView(this).apply {
                    setImageDrawable(art)
                    scaleType = ImageView.ScaleType.CENTER_CROP
                }, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(92)
                ).apply {
                    bottomMargin = dp(8)
                })
            }
            val lines = ArrayList<String>()
            if (elapsed > 0L) lines.add("• مدة الغياب عن الإمبراطورية: $durationLabel")
            if (constructions > 0) lines.add("• مبانٍ اكتمل تشييدها/ترقيتها: $constructions")
            if (training > 0) lines.add("• وحدات اكتمل تدريبها من الطابور: $training")
            if (completedResearch != null) lines.add("• بحث علمي اكتمل: $completedResearch")
            if (readyCollections > 0) lines.add("• مبانٍ إنتاجية جاهزة للتحصيل: $readyCollections")
            if (readyWorkerJobs > 0) lines.add("• مهام عمال جاهزة للاستلام: $readyWorkerJobs")
            if (lines.isEmpty()) lines.add("تم استئناف حالة إمبراطوريتك بنجاح.")

            container.addView(TextView(this).apply {
                text = lines.joinToString("\n")
                textSize = 13f
                setTextColor(0xFFE8F0F7.toInt())
                setPadding(dp(4), dp(4), dp(4), dp(4))
            })

            val builder = AlertDialog.Builder(this)
                .setTitle("ملخص العودة إلى الإمبراطورية")
                .setView(container)
                .setNegativeButton("متابعة اللعب", null)
            if (totalReady > 0) {
                builder.setPositiveButton("تحصيل الجاهز ($totalReady)") { _, _ ->
                    collectAllReadyResources()
                }
            }
            builder.show()
        } catch (_: Exception) {
        }
    }

    private fun showCampaignOutcomeDialog(
        snapshot: org.json.JSONObject,
        stageId: Int,
        title: String,
        isVictory: Boolean
    ) {
        try {
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            val container = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(14), dp(10), dp(14), dp(8))
            }
            val artPath = if (isVictory) "WIN_MEN.jpg" else "LOOSE_MEN.jpg"
            NativeUiAssets.drawable(this, artPath)?.let { drawable ->
                container.addView(ImageView(this).apply {
                    setImageDrawable(drawable)
                    scaleType = ImageView.ScaleType.FIT_CENTER
                }, LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(120)
                ).apply {
                    bottomMargin = dp(8)
                })
            }
            var rewardLine = ""
            snapshot.optJSONArray("campaigns")?.let { stages ->
                for (i in 0 until stages.length()) {
                    val s = stages.optJSONObject(i) ?: continue
                    if (s.optInt("id") == stageId) {
                        val claimed = s.optBoolean("reward_claimed", false)
                        val res = formatResourceCost(s.optJSONObject("reward_resources"))
                        val xp = s.optLong("reward_experience", 0L)
                        rewardLine = if (isVictory) {
                            if (claimed) "\n(تم استلام مكافأة الإنجاز الأول مسبقاً)"
                            else "\nالغنائم: $res  •  خبرة +$xp"
                        } else {
                            ""
                        }
                        break
                    }
                }
            }
            container.addView(TextView(this).apply {
                text = if (isVictory) {
                    "انتصار حاسم في مرحلة: $title!$rewardLine"
                } else {
                    "تراجع جيشك في مرحلة: $title.\nيمكنك العودة لإعادة تنظيم قواتك والمحاولة مجدداً."
                }
                textSize = 13f
                setTextColor(0xFFE8F0F7.toInt())
            })
            if (isVictory) {
                audio.play("collect.mp3")
            }
            AlertDialog.Builder(this)
                .setTitle(if (isVictory) "انتصار في الحملة!" else "هزيمة في المعركة")
                .setView(container)
                .setPositiveButton(if (isVictory) "استلام والعودة" else "العودة للقاعدة") { _, _ ->
                    finishActiveCampaign()
                }
                .setNegativeButton("بقاء في الخريطة", null)
                .show()
        } catch (_: Exception) {
        }
    }

    private fun showResearchDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val research = snapshot.optJSONObject("research") ?: run {
                status.text = "بيانات الأبحاث غير متوفرة"
                return
            }
            val bonuses = research.optJSONObject("bonuses")
            val hasDedicatedLab = research.optBoolean("has_dedicated_lab", false)
            val activeTechId = research.optString("active_tech_id").takeIf { it.isNotBlank() && it != "null" }
            val activeRemaining = research.optLong("active_remaining_seconds", 0L)
            val techs = research.optJSONArray("techs")
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            var dialog: AlertDialog? = null

            val techNamesById = HashMap<String, String>()
            if (techs != null) {
                for (i in 0 until techs.length()) {
                    val t = techs.optJSONObject(i) ?: continue
                    val tid = t.optString("id")
                    if (tid.isNotBlank()) techNamesById[tid] = t.optString("name", tid)
                }
            }

            val root = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(8), dp(12), dp(8))
            }
            val bonusLine = bonuses?.let {
                "مكافآت الأبحاث: ضرر +${it.optInt("unit_damage_bonus_pct")}% • صحة +${it.optInt("unit_hp_bonus_pct")}% • مدى +${it.optInt("unit_range_bonus")} • تدريب أسرع ${it.optInt("training_speed_bonus_pct")}% • أبراج +${it.optInt("turret_damage_bonus_pct")}% • تحصيل +${it.optInt("collection_bonus_pct")}%"
            } ?: "لا توجد مكافآت مفعلة بعد"
            val activeTechTitle = activeTechId?.let { techNamesById[it] ?: it }
            val activeLine = if (activeTechTitle != null) {
                "\nبحث جارٍ الآن: $activeTechTitle (متبقي ${activeRemaining}ث)"
            } else {
                ""
            }
            val summaryBox = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(10), dp(8), dp(10), dp(8))
                setBackgroundColor(0xFF172838.toInt())
            }
            summaryBox.addView(TextView(this).apply {
                text = bonusLine + activeLine
                textSize = 12f
                setTextColor(0xFFE3D2A8.toInt())
            })
            if (!hasDedicatedLab) {
                summaryBox.addView(TextView(this).apply {
                    text = "تنبيه: أنشئ 'مختبر الأبحاث' (Research Lab) وأكمل تشييده لفتح التقنيات المتقدمة."
                    textSize = 11f
                    setTextColor(0xFFFFB770.toInt())
                    setPadding(0, dp(4), 0, 0)
                })
            }
            if (activeTechId != null) {
                summaryBox.addView(makeButton("إلغاء البحث واسترداد الموارد") {
                    try {
                        surface.cancelResearch()
                        status.text = "تم إلغاء البحث الجاري واسترداد موارده بالكامل"
                        requestAutomaticSave()
                        dialog?.dismiss()
                        showResearchDialog()
                    } catch (error: Exception) {
                        status.text = error.message ?: "تعذر إلغاء البحث"
                    }
                }.apply {
                    setPadding(dp(8), dp(4), dp(8), dp(4))
                })
            }
            root.addView(summaryBox)

            val list = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(8), 0, dp(4))
            }
            if (techs != null) {
                for (i in 0 until techs.length()) {
                    val tech = techs.optJSONObject(i) ?: continue
                    val id = tech.optString("id")
                    val name = tech.optString("name", id)
                    val desc = tech.optString("description", "")
                    val minLvl = tech.optInt("min_level", 1)
                    val requiresDedicatedLab = tech.optBoolean("requires_dedicated_lab", false)
                    val dur = tech.optLong("duration_seconds", 0L)
                    val xp = tech.optLong("experience_reward", 0L)
                    val completed = tech.optBoolean("completed", false)
                    val active = tech.optBoolean("active", false)
                    val unlocked = tech.optBoolean("unlocked", false)
                    val canAfford = tech.optBoolean("can_afford", false)
                    val remSecs = tech.optLong("remaining_seconds", 0L)
                    val prereqs = tech.optJSONArray("prerequisite_ids")?.let { arr ->
                        (0 until arr.length()).mapNotNull { idx ->
                            arr.optString(idx).takeIf { s -> s.isNotBlank() }?.let { pid -> techNamesById[pid] ?: pid }
                        }.joinToString("، ")
                    }.orEmpty()
                    val costStr = formatResourceCost(tech.optJSONObject("cost"))
                    val badge = when {
                        completed -> "مكتمل"
                        active -> "قيد البحث (${remSecs}ث)"
                        requiresDedicatedLab && !hasDedicatedLab -> "يتطلب مختبر أبحاث"
                        !unlocked -> "يتطلب مستوى $minLvl" + if (prereqs.isNotBlank()) " / أبحاث سابقة" else ""
                        !canAfford -> "موارد غير كافية"
                        else -> "متاح للبحث"
                    }

                    val card = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(dp(10), dp(8), dp(10), dp(8))
                        setBackgroundColor(if (completed) 0xFF18342A.toInt() else 0xFF172838.toInt())
                    }
                    card.addView(TextView(this).apply {
                        text = "$name  [$badge]"
                        textSize = 14f
                        setTextColor(0xFFE8F0F7.toInt())
                        setTypeface(typeface, android.graphics.Typeface.BOLD)
                    })
                    val prereqLine = if (prereqs.isNotBlank()) "\nالمتطلب السابق: $prereqs" else ""
                    val labTag = if (requiresDedicatedLab) " • يتطلب مختبر أبحاث" else ""
                    card.addView(TextView(this).apply {
                        text = "$desc$prereqLine\nالتكلفة: $costStr  •  المدة: ${dur}ث  •  خبرة +$xp$labTag"
                        textSize = 12f
                        setTextColor(0xFFCAD5DF.toInt())
                        setPadding(0, dp(4), 0, dp(4))
                    })
                    if (!completed && !active && activeTechId == null && unlocked && canAfford) {
                        card.addView(makeButton("بدء البحث") {
                            try {
                                surface.startResearch(id)
                                status.text = "بدأ بحث: $name"
                                audio.play("construcc.mp3")
                                requestAutomaticSave()
                                dialog?.dismiss()
                                showResearchDialog()
                            } catch (error: Exception) {
                                status.text = error.message ?: "تعذر بدء البحث"
                            }
                        })
                    }
                    list.addView(card, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        bottomMargin = dp(7)
                    })
                }
            }
            root.addView(ScrollView(this).apply { addView(list) }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.52f).toInt().coerceAtLeast(dp(140))
            ))
            dialog = AlertDialog.Builder(this)
                .setTitle("مختبر الأبحاث والتطوير")
                .setView(root)
                .setPositiveButton("تحديث") { _, _ -> showResearchDialog() }
                .setNegativeButton("إغلاق", null)
                .create()
            dialog.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر فتح مختبر الأبحاث"
        }
    }

    private fun showCampaignsDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val active = snapshot.optJSONObject("active_campaign")
            if (active != null) {
                AlertDialog.Builder(this)
                    .setTitle("حملة عسكرية نشطة")
                    .setMessage("تخوض حالياً معركة: ${active.optString("title")}.\nيمكنك إنهاء المعركة أو الانسحاب عبر الشريط العلوي.")
                    .setPositiveButton("إنهاء/عودة") { _, _ -> finishActiveCampaign() }
                    .setNegativeButton("متابعة القتال", null)
                    .show()
                return
            }
            val stages = snapshot.optJSONArray("campaigns")
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            var dialog: AlertDialog? = null
            var completedCount = 0
            val totalCount = stages?.length() ?: 0
            if (stages != null) {
                for (i in 0 until totalCount) {
                    if (stages.optJSONObject(i)?.optBoolean("completed", false) == true) completedCount++
                }
            }
            val root = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(8), dp(12), dp(8))
            }
            root.addView(TextView(this).apply {
                text = "التقدم في الحملات الفردية: $completedCount / $totalCount مراحل مكتملة"
                textSize = 12f
                setTextColor(0xFFE3D2A8.toInt())
                setPadding(dp(8), dp(6), dp(8), dp(6))
                setBackgroundColor(0xFF172838.toInt())
            })
            val list = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(8), 0, dp(4))
            }
            if (stages != null) {
                for (i in 0 until stages.length()) {
                    val stage = stages.optJSONObject(i) ?: continue
                    val stageId = stage.optInt("id")
                    val title = stage.optString("title", "مرحلة $stageId")
                    val desc = stage.optString("description", "")
                    val minLvl = stage.optInt("min_level", 1)
                    val prereqStageId = if (stage.isNull("prerequisite_stage_id")) 0 else stage.optInt("prerequisite_stage_id", 0)
                    val unlocked = stage.optBoolean("unlocked", false)
                    val completed = stage.optBoolean("completed", false)
                    val claimed = stage.optBoolean("reward_claimed", false)
                    val mapW = stage.optInt("map_width", 20)
                    val mapH = stage.optInt("map_height", 20)
                    val enemyBuildings = stage.optInt("enemy_building_count", 0)
                    val enemyUnits = stage.optInt("enemy_unit_count", 0)
                    val rewardStr = formatResourceCost(stage.optJSONObject("reward_resources"))
                    val xp = stage.optLong("reward_experience", 0L)
                    val stateBadge = when {
                        completed && claimed -> "مكتملة (تم الاستلام)"
                        completed -> "مكتملة"
                        unlocked -> "متاحة للهجوم"
                        prereqStageId > 0 -> "يتطلب مستوى $minLvl وإتمام المرحلة #$prereqStageId"
                        else -> "مقفلة (مستوى $minLvl+)"
                    }
                    val card = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(dp(10), dp(8), dp(10), dp(8))
                        setBackgroundColor(if (completed) 0xFF19322B.toInt() else 0xFF172838.toInt())
                    }
                    val headerRow = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                    }
                    NativeUiAssets.drawable(this, "chapters/chapter_${stageId}.jpg")?.let { art ->
                        headerRow.addView(ImageView(this).apply {
                            setImageDrawable(art)
                            scaleType = ImageView.ScaleType.CENTER_CROP
                        }, LinearLayout.LayoutParams(dp(76), dp(52)).apply {
                            marginEnd = dp(8)
                        })
                    }
                    val titleCol = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                    }
                    titleCol.addView(TextView(this).apply {
                        text = "$stageId. $title"
                        textSize = 14f
                        setTextColor(0xFFE8F0F7.toInt())
                        setTypeface(typeface, android.graphics.Typeface.BOLD)
                    })
                    titleCol.addView(TextView(this).apply {
                        text = stateBadge
                        textSize = 11f
                        setTextColor(if (unlocked) 0xFF9EC7B2.toInt() else 0xFFFFB770.toInt())
                    })
                    headerRow.addView(titleCol, LinearLayout.LayoutParams(
                        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
                    ))
                    card.addView(headerRow)
                    card.addView(TextView(this).apply {
                        val garrisonInfo = if (enemyBuildings > 0 || enemyUnits > 0) {
                            "\nساحة $mapW×$mapH  •  $enemyBuildings مبانٍ  •  $enemyUnits وحدات معادية"
                        } else {
                            ""
                        }
                        text = "$desc$garrisonInfo\nغنائم أول فوز: $rewardStr  •  خبرة +$xp"
                        textSize = 12f
                        setTextColor(0xFFCAD5DF.toInt())
                        setPadding(0, dp(4), 0, dp(4))
                    })
                    if (unlocked) {
                        card.addView(makeButton(if (completed) "إعادة المعركة" else "بدء الحملة") {
                            try {
                                shownCampaignOutcomeKey = null
                                surface.startCampaign(stageId)
                                status.text = "بدأت معركة الحملة: $title — وجّه وحداتك نحو الأعداء"
                                audio.play("RobotShot1.mp3")
                                dialog?.dismiss()
                            } catch (error: Exception) {
                                status.text = error.message ?: "تعذر بدء الحملة"
                            }
                        })
                    }
                    list.addView(card, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        bottomMargin = dp(7)
                    })
                }
            }
            root.addView(ScrollView(this).apply { addView(list) }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.54f).toInt().coerceAtLeast(dp(140))
            ))
            dialog = AlertDialog.Builder(this)
                .setTitle("حملات الإمبراطورية (12 مرحلة)")
                .setView(root)
                .setNegativeButton("إغلاق", null)
                .create()
            dialog.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر فتح الحملات"
        }
    }

    private fun showEmpireNameDialog() {
        val snapshot = runCatching {
            org.json.JSONObject(surface.snapshotJson())
        }.getOrNull()
        val currentName = snapshot?.optString("empire_name", "").orEmpty()
        val input = EditText(this).apply {
            setSingleLine(true)
            maxLines = 1
            setText(currentName)
            hint = "مثال: مملكة الفجر"
            filters = arrayOf(android.text.InputFilter.LengthFilter(24))
            setPadding(
                (16 * resources.displayMetrics.density).toInt(),
                (12 * resources.displayMetrics.density).toInt(),
                (16 * resources.displayMetrics.density).toInt(),
                (12 * resources.displayMetrics.density).toInt()
            )
        }
        AlertDialog.Builder(this)
            .setTitle("اسم الإمبراطورية")
            .setMessage("اختر اسمًا من حرف إلى 24 حرفًا. سيُحفظ الاسم داخل عالمك.")
            .setView(input)
            .setPositiveButton("حفظ الاسم") { _, _ ->
                val name = input.text.toString().trim()
                if (name.isEmpty()) {
                    status.text = "اكتب اسمًا للإمبراطورية أولاً"
                    showEmpireNameDialog()
                    return@setPositiveButton
                }
                try {
                    val latest = org.json.JSONObject(surface.snapshotJson())
                    val nextSequence = latest.optLong("command_seq", 0L) + 1L
                    val command = org.json.JSONObject()
                        .put("seq", nextSequence)
                        .put(
                            "command",
                            org.json.JSONObject()
                                .put("type", "set_empire_name")
                                .put("name", name)
                        )
                        .toString()
                    gameSession.applyCommandJson(command)
                    requestAutomaticSave()
                    val updated = org.json.JSONObject(surface.snapshotJson())
                    status.text = "اسم الإمبراطورية: " +
                        updated.optString("empire_name", name)
                } catch (error: Exception) {
                    status.text = error.message ?: "تعذر حفظ اسم الإمبراطورية"
                }
            }
            .setNegativeButton("إلغاء", null)
            .show()
    }

    private fun showGoalsDialog() {
        try {
            val snapshot = org.json.JSONObject(surface.snapshotJson())
            val goals = snapshot.optJSONArray("goals")
            val density = resources.displayMetrics.density
            fun dp(value: Int): Int = (value * density).toInt()
            var dialog: AlertDialog? = null
            val allGoals = ArrayList<org.json.JSONObject>()
            var readyCount = 0
            var claimedCount = 0
            if (goals != null) {
                for (i in 0 until goals.length()) {
                    val g = goals.optJSONObject(i) ?: continue
                    val claimed = g.optBoolean("claimed", false)
                    val completed = g.optBoolean("completed", false)
                    if (claimed) claimedCount++ else if (completed) readyCount++
                    allGoals.add(g)
                }
            }
            // Show claimable goals first, then active in-progress goals, then claimed goals.
            allGoals.sortWith(compareBy(
                { g ->
                    val claimed = g.optBoolean("claimed", false)
                    val completed = g.optBoolean("completed", false)
                    when {
                        !claimed && completed -> 0
                        !claimed -> 1
                        else -> 2
                    }
                },
                { g -> g.optLong("id") }
            ))

            val root = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), dp(8), dp(12), dp(8))
            }
            root.addView(TextView(this).apply {
                text = "جاهزة للاستلام: $readyCount  •  مستلمة: $claimedCount / ${allGoals.size}"
                textSize = 12f
                setTextColor(0xFFE3D2A8.toInt())
                setPadding(dp(8), dp(6), dp(8), dp(6))
                setBackgroundColor(0xFF172838.toInt())
            })

            val questStats = snapshot.optJSONObject("quest_statistics")
            val collected = questStats?.optJSONObject("lifetime_collected_resources")
            val events = questStats?.optJSONObject("lifetime_collection_events")
            root.addView(TextView(this).apply {
                val empireName = snapshot.optString("empire_name", "").ifBlank { "لم يُحدد بعد" }
                text = "الإمبراطورية: $empireName\n" +
                    "إحصاءاتك الدائمة\n" +
                    "ذهب ${collected?.optLong("gold", 0L) ?: 0L}  •  نقد ${collected?.optLong("cash", 0L) ?: 0L}  •  خشب ${collected?.optLong("wood", 0L) ?: 0L}\n" +
                    "نفط ${collected?.optLong("oil", 0L) ?: 0L}  •  فولاذ ${collected?.optLong("steel", 0L) ?: 0L}\n" +
                    "مرات جمع الذهب: ${events?.optLong("gold", 0L) ?: 0L}  •  مرات جمع الخشب: ${events?.optLong("wood", 0L) ?: 0L}\n" +
                    "أشجار محصودة: ${questStats?.optLong("lifetime_trees_harvested", 0L) ?: 0L}  •  مبانٍ معادية مدمرة: ${questStats?.optLong("enemy_buildings_destroyed", 0L) ?: 0L}\n" +
                    "وحدات معادية مهزومة: ${questStats?.optLong("enemy_units_defeated", 0L) ?: 0L}  •  ترولز: ${questStats?.optLong("trolls_defeated", 0L) ?: 0L}\n" +
                    "وحدات تم تدريبها: ${questStats?.optLong("lifetime_units_trained", 0L) ?: 0L}  •  أوامر حركة جماعية: ${questStats?.optLong("lifetime_group_move_orders", 0L) ?: 0L}\n" +
                    "توسعات الأراضي المحفوظة من قريتك القديمة: ${questStats?.optLong("lifetime_expansions_bought", 0L) ?: 0L}"
                textSize = 11f
                setTextColor(0xFFCAD5DF.toInt())
                setPadding(dp(8), dp(8), dp(8), dp(8))
                setBackgroundColor(0xFF172838.toInt())
            })
            val list = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(8), 0, dp(4))
            }
            if (allGoals.isEmpty()) {
                list.addView(TextView(this).apply {
                    text = "لا توجد مهام مسجلة حالياً."
                    setTextColor(0xFFCAD5DF.toInt())
                })
            } else {
                val limit = allGoals.size.coerceAtMost(95)
                for (i in 0 until limit) {
                    val goal = allGoals[i]
                    val goalId = goal.optLong("id")
                    val title = goal.optString("title", "مهمة #$goalId")
                    val hint = goal.optString("hint", "")
                    val desc = goal.optString("description", "")
                    val reward = goal.optLong("reward", 0L)
                    val claimed = goal.optBoolean("claimed", false)
                    val progress = goal.optLong("progress", 0L)
                    val target = goal.optLong("target", 1L).coerceAtLeast(1L)
                    val completed = goal.optBoolean("completed", false)

                    val cardColor = when {
                        claimed -> 0xFF1A2A28.toInt()
                        completed -> 0xFF1A3A2E.toInt()
                        else -> 0xFF172838.toInt()
                    }
                    val card = LinearLayout(this).apply {
                        orientation = LinearLayout.VERTICAL
                        setPadding(dp(10), dp(8), dp(10), dp(8))
                        setBackgroundColor(cardColor)
                    }
                    val headerRow = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                    }
                    val iconIndex = (((goalId - 1L).coerceAtLeast(0L) % 10L) + 1L).toInt()
                    NativeUiAssets.drawable(this, "goals/$iconIndex.png")?.let { icon ->
                        headerRow.addView(ImageView(this).apply {
                            setImageDrawable(icon)
                            scaleType = ImageView.ScaleType.FIT_CENTER
                        }, LinearLayout.LayoutParams(dp(30), dp(30)).apply {
                            marginEnd = dp(8)
                        })
                    }
                    val statusTag = when {
                        claimed -> "مستلمة"
                        completed -> "جاهزة للاستلام!"
                        else -> "قيد التنفيذ"
                    }
                    headerRow.addView(TextView(this).apply {
                        text = "$title  •  +$reward ذهب [$statusTag]"
                        textSize = 13f
                        setTextColor(
                            when {
                                claimed -> 0xFF9EC7B2.toInt()
                                completed -> 0xFFFFE6A6.toInt()
                                else -> 0xFFE8F0F7.toInt()
                            }
                        )
                        setTypeface(typeface, android.graphics.Typeface.BOLD)
                    }, LinearLayout.LayoutParams(
                        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
                    ))
                    card.addView(headerRow)
                    card.addView(TextView(this).apply {
                        text = listOf(hint, desc).filter { it.isNotBlank() }.joinToString("\n")
                        textSize = 12f
                        setTextColor(0xFFCAD5DF.toInt())
                        setPadding(0, dp(4), 0, dp(4))
                    })
                    val shownProgress = if (claimed) target else progress.coerceAtMost(target)
                    card.addView(ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
                        max = target.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                        setProgress(shownProgress.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
                    }, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        dp(8)
                    ))
                    card.addView(TextView(this).apply {
                        text = "التقدم: $shownProgress / $target"
                        textSize = 11f
                        setTextColor(if (completed) 0xFF9EC7B2.toInt() else 0xFF9BAAB8.toInt())
                        setPadding(0, dp(2), 0, dp(4))
                    })
                    if (!claimed && completed) {
                        card.addView(makeButton("استلام المكافأة") {
                            try {
                                val gained = surface.claimGoal(goalId)
                                status.text = "تم إتمام المهمة واستلام +$gained ذهب"
                                audio.play("collect.mp3")
                                requestAutomaticSave()
                                dialog?.dismiss()
                                showGoalsDialog()
                            } catch (error: Exception) {
                                status.text = error.message ?: "تعذر استلام مكافأة المهمة"
                            }
                        })
                    }
                    list.addView(card, LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        bottomMargin = dp(7)
                    })
                }
            }
            root.addView(ScrollView(this).apply { addView(list) }, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.54f).toInt().coerceAtLeast(dp(140))
            ))
            dialog = AlertDialog.Builder(this)
                .setTitle("المهام والأهداف")
                .setView(root)
                .setNegativeButton("إغلاق", null)
                .create()
            dialog.show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تحميل المهام"
        }
    }

    private fun showLegacyImportDialog() {
        val density = resources.displayMetrics.density
        fun dp(value: Int): Int = (value * density).toInt()
        val jsonInput = EditText(this).apply {
            hint = "الصق هنا محتوى ملف الحفظ القديم (JSON)..."
            minLines = 4
            maxLines = 8
            textSize = 12f
            setTextColor(0xFFE8F0F7.toInt())
            setHintTextColor(0xFF91A2B3.toInt())
            setBackgroundColor(0xFF1B2D3D.toInt())
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(8), dp(14), dp(8))
            addView(TextView(this@MainActivity).apply {
                text = "استورد قرية Social Wars قديمة من ملف JSON الأصلي أو عبر لصق النص أدناه."
                textSize = 12f
                setTextColor(0xFFCAD5DF.toInt())
                setPadding(0, 0, 0, dp(8))
            })
            addView(makeButton("اختيار ملف من الجهاز") {
                val picker = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                }
                startActivityForResult(picker, REQUEST_IMPORT_LEGACY_SAVE)
            })
            addView(jsonInput, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(8)
            })
        }
        AlertDialog.Builder(this)
            .setTitle("استيراد حفظ قديم")
            .setView(content)
            .setPositiveButton("استيراد النص") { _, _ ->
                val raw = jsonInput.text?.toString()?.trim().orEmpty()
                if (raw.isEmpty()) {
                    status.text = "الصق بيانات JSON أولاً أو اختر ملفاً"
                } else {
                    importLegacyJsonBytes(raw.toByteArray(Charsets.UTF_8))
                }
            }
            .setNegativeButton("إلغاء", null)
            .show()
    }

    private fun importLegacyJsonBytes(bytes: ByteArray) {
        try {
            val imported = NativeGameSession.loadLegacy(bytes)
            gameSession = imported
            selectedUnitId = null
            nextSpawnCell = 0
            shownCampaignOutcomeKey = null
            surface.replaceSession(imported)
            persistWorldAtomically(surface.saveSession())
            status.text = "تم استيراد الحفظ القديم وحفظه في النظام الجديد بنجاح"
            audio.play("collect.mp3")
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر استيراد ملف الحفظ القديم"
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_IMPORT_LEGACY_SAVE && resultCode == RESULT_OK) {
            val uri = data?.data ?: return
            try {
                val bytes = contentResolver.openInputStream(uri)?.use { input ->
                    val out = ByteArrayOutputStream()
                    val buf = ByteArray(8 * 1024)
                    var total = 0
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > MAX_SAVE_BYTES) {
                            throw IOException("حجم الملف يتجاوز 16 MiB")
                        }
                        out.write(buf, 0, n)
                    }
                    out.toByteArray()
                } ?: throw IOException("تعذر فتح الملف المحدد")
                importLegacyJsonBytes(bytes)
            } catch (error: Exception) {
                status.text = error.message ?: "تعذر قراءة الملف المختار"
            }
        }
    }

    private fun toggleMusic() {
        musicMode = (musicMode + 1) % 3
        getSharedPreferences(SETTINGS_FILE, MODE_PRIVATE)
            .edit()
            .putInt(MUSIC_MODE_KEY, musicMode)
            .apply()
        when (musicMode) {
            0 -> {
                audio.setMusicEnabled(false)
                status.text = "الموسيقى متوقفة"
            }
            1 -> {
                audio.setMusicEnabled(true, battleTrack = false)
                status.text = "موسيقى الخلفية الأصلية"
            }
            2 -> {
                audio.setMusicEnabled(true, battleTrack = true)
                status.text = "موسيقى المعركة الأصلية"
            }
        }
    }

    private fun saveWorld() {
        try {
            automaticSaveHandler.removeCallbacks(automaticSaveTask)
            persistWorldAtomically(surface.saveSession())
            status.text = "تم حفظ عالمك بأمان على الجهاز"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر حفظ العالم"
        }
    }

    private fun restoreWorld() {
        automaticSaveHandler.removeCallbacks(automaticSaveTask)
        val file = File(filesDir, SAVE_FILE)
        val backup = File(filesDir, "$SAVE_FILE.bak")
        if (!file.isFile && !backup.isFile) {
            status.text = "لا يوجد حفظ سابق"
            return
        }
        try {
            val restored = NativeGameSession.load(readWorldSaveAtomically())
            gameSession = restored
            selectedUnitId = null
            nextSpawnCell = 0
            shownCampaignOutcomeKey = null
            surface.replaceSession(restored)
            status.text = "تم استعادة العالم؛ درّب وحدة لإصدار الأوامر"
            maybeShowOfflineSummaryDialog()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر استعادة العالم"
        }
    }

    private fun persistWorldAtomically(bytes: ByteArray) {
        if (bytes.isEmpty() || bytes.size > MAX_SAVE_BYTES) {
            throw IOException("حجم ملف الحفظ خارج الحدود المسموح بها")
        }
        val atomicFile = AtomicFile(File(filesDir, SAVE_FILE))
        var output: FileOutputStream? = null
        try {
            output = atomicFile.startWrite()
            output.write(bytes)
            atomicFile.finishWrite(output)
        } catch (error: Exception) {
            output?.let { stream -> atomicFile.failWrite(stream) }
            throw error
        }
    }

    private fun readWorldSaveAtomically(): ByteArray {
        val atomicFile = AtomicFile(File(filesDir, SAVE_FILE))
        atomicFile.openRead().use { input ->
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(8 * 1024)
            var total = 0
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                total += count
                if (total > MAX_SAVE_BYTES) {
                    throw IOException("ملف الحفظ أكبر من الحد المسموح")
                }
                output.write(buffer, 0, count)
            }
            if (total == 0) throw IOException("ملف الحفظ فارغ")
            return output.toByteArray()
        }
    }

    override fun onResume() {
        super.onResume()
        activityResumed = true
        surface.onResume()
        if (::audio.isInitialized) audio.resumeAfterForeground()
        updateWorkerStatusRefresh()
    }

    override fun onPause() {
        activityResumed = false
        updateWorkerStatusRefresh()
        automaticSaveHandler.removeCallbacks(automaticSaveTask)
        if (::audio.isInitialized) audio.pauseForBackground()
        surface.onPause()
        // Persist the current Rust world whenever Android backgrounds the Activity.
        runCatching {
            if (::surface.isInitialized && ::gameSession.isInitialized) {
                persistWorldAtomically(surface.saveSession())
            }
        }.onFailure { error ->
            if (::status.isInitialized) {
                status.text = error.message ?: "تعذر حفظ العالم تلقائياً"
            }
        }
        super.onPause()
    }

    override fun onDestroy() {
        workerStatusPanelOpen = false
        workerStatusHandler.removeCallbacks(workerStatusRefreshTask)
        automaticSaveHandler.removeCallbacks(automaticSaveTask)
        if (::audio.isInitialized) audio.close()
        if (::gameSession.isInitialized) gameSession.close()
        super.onDestroy()
    }

    private fun showSettingsDialog() {
        val density = resources.displayMetrics.density
        fun dp(value: Int): Int = (value * density).toInt()
        val preferences = getSharedPreferences(SETTINGS_FILE, MODE_PRIVATE)
        val currentScale = uiScale.coerceIn(MIN_UI_SCALE, MAX_UI_SCALE)
        val label = TextView(this).apply {
            text = "حجم الأزرار ولوحات الاختيار: " + (currentScale * 100).toInt() + "%"
            textSize = 14f
            setTextColor(0xFFE8F0F7.toInt())
            setPadding(dp(8), dp(8), dp(8), dp(4))
        }
        val description = TextView(this).apply {
            text = "غيّر الحجم ومستوى الصوت لتناسب شاشة هاتفك. تُحفظ الإعدادات تلقائياً."
            textSize = 12f
            setTextColor(0xFFB6C4D1.toInt())
            setPadding(dp(8), dp(2), dp(8), dp(8))
        }
        val effectsToggle = CheckBox(this).apply {
            text = "تشغيل الأصوات والمؤثرات"
            textSize = 13f
            setTextColor(0xFFE8F0F7.toInt())
            isChecked = preferences.getBoolean(EFFECTS_ENABLED_KEY, true)
            setPadding(dp(8), dp(6), dp(8), dp(6))
        }

        val effectsVolumeLabel = TextView(this).apply {
            textSize = 12f
            setTextColor(0xFFE8F0F7.toInt())
            setPadding(dp(8), dp(4), dp(8), 0)
        }
        val effectsVolumeSeek = SeekBar(this).apply {
            max = 100
            progress = (audio.currentEffectsVolume() * 100f).toInt().coerceIn(0, max)
        }
        effectsVolumeLabel.text = "مستوى المؤثرات: " + effectsVolumeSeek.progress + "%"
        effectsVolumeSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                effectsVolumeLabel.text = "مستوى المؤثرات: " + progress + "%"
            }
            override fun onStartTrackingTouch(bar: SeekBar?) = Unit
            override fun onStopTrackingTouch(bar: SeekBar?) = Unit
        })

        val musicVolumeLabel = TextView(this).apply {
            textSize = 12f
            setTextColor(0xFFE8F0F7.toInt())
            setPadding(dp(8), dp(4), dp(8), 0)
        }
        val musicVolumeSeek = SeekBar(this).apply {
            max = 100
            progress = (audio.currentMusicVolume() * 100f).toInt().coerceIn(0, max)
        }
        musicVolumeLabel.text = "مستوى الموسيقى: " + musicVolumeSeek.progress + "%"
        musicVolumeSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                musicVolumeLabel.text = "مستوى الموسيقى: " + progress + "%"
            }
            override fun onStartTrackingTouch(bar: SeekBar?) = Unit
            override fun onStopTrackingTouch(bar: SeekBar?) = Unit
        })

        val seekBar = SeekBar(this).apply {
            max = ((MAX_UI_SCALE - MIN_UI_SCALE) * 100).toInt()
            progress = ((currentScale - MIN_UI_SCALE) * 100).toInt().coerceIn(0, max)
        }
        seekBar.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                val selected = (MIN_UI_SCALE * 100 + progress).toInt()
                label.text = "حجم الأزرار ولوحات الاختيار: " + selected + "%"
            }
            override fun onStartTrackingTouch(bar: SeekBar?) = Unit
            override fun onStopTrackingTouch(bar: SeekBar?) = Unit
        })
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(6), dp(16), dp(4))
            addView(description)
            addView(effectsToggle)
            addView(effectsVolumeLabel)
            addView(effectsVolumeSeek, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(musicVolumeLabel)
            addView(musicVolumeSeek, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(label)
            addView(seekBar, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ))
            addView(TextView(this@MainActivity).apply {
                text = "80% أصغر  •  100% افتراضي  •  140% أكبر"
                textSize = 11f
                setTextColor(0xFF9EAFBE.toInt())
                gravity = Gravity.CENTER
                setPadding(0, dp(4), 0, dp(6))
            })
        }
        AlertDialog.Builder(this)
            .setTitle("إعدادات الواجهة والصوت")
            .setView(ScrollView(this).apply { addView(content) })
            .setPositiveButton("تطبيق") { _, _ ->
                val selectedScale = (MIN_UI_SCALE * 100 + seekBar.progress).toInt() / 100f
                val selectedEffectsVolume = effectsVolumeSeek.progress / 100f
                val selectedMusicVolume = musicVolumeSeek.progress / 100f
                preferences.edit()
                    .putBoolean(EFFECTS_ENABLED_KEY, effectsToggle.isChecked)
                    .putFloat(EFFECTS_VOLUME_KEY, selectedEffectsVolume)
                    .putFloat(MUSIC_VOLUME_KEY, selectedMusicVolume)
                    .apply()
                audio.setEffectsEnabled(effectsToggle.isChecked)
                audio.setEffectsVolume(selectedEffectsVolume)
                audio.setMusicVolume(selectedMusicVolume)
                applyInterfaceScale(selectedScale)
            }
            .setNeutralButton("الافتراضي") { _, _ ->
                preferences.edit()
                    .putBoolean(EFFECTS_ENABLED_KEY, true)
                    .putFloat(EFFECTS_VOLUME_KEY, 0.85f)
                    .putFloat(MUSIC_VOLUME_KEY, 0.35f)
                    .putInt(MUSIC_MODE_KEY, 0)
                    .apply()
                audio.setEffectsEnabled(true)
                audio.setEffectsVolume(0.85f)
                audio.setMusicVolume(0.35f)
                musicMode = 0
                audio.setMusicEnabled(false)
                applyInterfaceScale(DEFAULT_UI_SCALE)
            }
            .setNegativeButton("إغلاق", null)
            .show()
    }

    private fun applyInterfaceScale(requestedScale: Float) {
        uiScale = requestedScale.coerceIn(MIN_UI_SCALE, MAX_UI_SCALE)
        getSharedPreferences(SETTINGS_FILE, MODE_PRIVATE)
            .edit()
            .putFloat(UI_SCALE_KEY, uiScale)
            .apply()
        val root = rootContainer
        val currentPanel = controlsPanel
        if (root != null && currentPanel != null) {
            val index = root.indexOfChild(currentPanel)
            val params = currentPanel.layoutParams
            if (index >= 0 && params != null) {
                root.removeView(currentPanel)
                val replacement = buildControls()
                controlsPanel = replacement
                root.addView(replacement, index, params)
            }
        }
        status.text = "تم حفظ حجم الواجهة: " + (uiScale * 100).toInt() + "%"
    }

    private fun requestAutomaticSave() {
        automaticSaveHandler.removeCallbacks(automaticSaveTask)
        automaticSaveHandler.postDelayed(automaticSaveTask, AUTOMATIC_SAVE_DELAY_MS)
    }

    private fun updateWorkerStatusRefresh() {
        workerStatusHandler.removeCallbacks(workerStatusRefreshTask)
        if (activityResumed && workerStatusPanelOpen) {
            workerStatusHandler.post(workerStatusRefreshTask)
        }
    }

    private companion object {
        const val SAVE_FILE = "socialwars-native-world.json"
        const val MAX_SAVE_BYTES = 16 * 1024 * 1024
        const val WORKER_STATUS_REFRESH_INTERVAL_MS = 1_000L
        const val AUTOMATIC_SAVE_DELAY_MS = 1_200L
        const val SETTINGS_FILE = "socialwars-native-settings"
        const val UI_SCALE_KEY = "ui_scale"
        const val MUSIC_MODE_KEY = "music_mode"
        const val EFFECTS_ENABLED_KEY = "effects_enabled"
        const val EFFECTS_VOLUME_KEY = "effects_volume"
        const val MUSIC_VOLUME_KEY = "music_volume"
        const val DEFAULT_UI_SCALE = 1.0f
        const val MIN_UI_SCALE = 0.8f
        const val MAX_UI_SCALE = 1.4f
        const val REQUEST_IMPORT_LEGACY_SAVE = 4091
    }
}
