package com.socialwars.nativehost

import android.app.Activity
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.ImageView
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.HorizontalScrollView
import android.widget.TextView
import java.io.File

class MainActivity : Activity() {
    private lateinit var surface: SocialWarsSurface
    private lateinit var gameSession: NativeGameSession
    private lateinit var status: TextView
    private lateinit var resourcesHud: LinearLayout
    private val resourceValueViews = ArrayList<TextView>(5)
    private var selectedUnitId: Long? = null
    private var nextSpawnCell = 0
    private var restoredAtStartup = false
    private var startupSaveRejected = false

    private val spawnCells = (0..15).flatMap { y ->
        (0..15).map { x -> x to y }
    }.asReversed()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.decorView.systemUiVisibility = (
            View.SYSTEM_UI_FLAG_FULLSCREEN
                or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
            )

        gameSession = restoreOrCreateStartingSession()
        surface = SocialWarsSurface(this, gameSession)
        val root = FrameLayout(this).apply {
            addView(surface, FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            ))
        }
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
            "ذهب" to "expansion_gold.jpg",
            "نقد" to "expansion_cash.jpg",
            "خشب" to "collect_w0.jpg",
            "نفط" to "collect_o0.jpg",
            "فولاذ" to "collect_s0.jpg"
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
        root.addView(resourcesHud, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.CENTER_HORIZONTAL
        ).apply {
            topMargin = (42 * resources.displayMetrics.density).toInt()
        })
        if (restoredAtStartup) {
            status.text = "تم استعادة عالمك تلقائياً"
        } else if (startupSaveRejected) {
            status.text = "تعذر قراءة الحفظ السابق؛ تم إنشاء عالم جديد"
        }
        surface.onCommandFeedback = { message -> status.text = message }
        surface.onWorldStatus = { message -> updateResourceHud(message) }
        root.addView(buildControls(), FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM
        ))
        setContentView(root)
    }

    private fun updateResourceHud(message: String) {
        val amounts = Regex("\\d+").findAll(message).mapNotNull {
            it.value.toLongOrNull()
        }.toList()
        if (amounts.size == resourceValueViews.size) {
            resourceValueViews.forEachIndexed { index, view ->
                view.text = amounts[index].toString()
            }
        }
    }

    private fun restoreOrCreateStartingSession(): NativeGameSession {
        val file = File(filesDir, SAVE_FILE)
        if (file.isFile) {
            if (file.length() in 1L..(16L * 1024L * 1024L)) {
                runCatching { NativeGameSession.load(file.readBytes()) }
                    .onSuccess {
                        restoredAtStartup = true
                        return it
                    }
                    .onFailure {
                        startupSaveRejected = true
                    }
            } else {
                startupSaveRejected = true
            }
        }
        return createStartingSession()
    }

    private fun createStartingSession(): NativeGameSession {
        val session = NativeGameSession.create(
            width = 16,
            height = 16,
            resources = NativeResources(
                gold = 20_000,
                cash = 2_000,
                wood = 5_000,
                oil = 5_000,
                steel = 5_000
            )
        )
        try {
            // Starter village from original 1.5.4 definitions, costs and footprints.
            session.placeBuilding(1, 1, 1)       // House I
            session.placeBuilding(26, 4, 1)      // Command Center
            session.placeBuilding(40, 9, 1)      // Jeep Garage I
            session.placeBuilding(22, 1, 4)      // Turret I
            session.placeBuilding(2, 1, 5)       // Wood Factory I
            session.placeBuilding(3, 4, 6)       // Oil Factory I
            session.placeBuilding(18, 8, 6)      // Market I
            session.placeBuilding(28, 0, 8)      // Hospital
            session.placeBuilding(4, 6, 8)       // Steel Factory I
            session.placeBuilding(5, 6, 5)       // Gold Factory I
            session.placeBuilding(30, 12, 6)     // Academy I
            session.placeBuilding(47, 13, 0)     // House II
            session.placeBuilding(50, 13, 3)     // Bunker I
            session.placeBuilding(54, 13, 9)     // Helicopter Hangar I
            session.placeBuilding(61, 4, 12)     // Allies Building
            session.placeBuilding(89, 0, 12)     // Nuclear Plant
            session.placeBuilding(37, 8, 11)     // Hangar I
            session.placeBuilding(92, 2, 7)      // Apple Tree
            session.placeBuilding(92, 3, 7)      // Apple Tree
            session.placeBuilding(93, 15, 3)     // Pear Tree
            session.placeBuilding(93, 15, 4)     // Pear Tree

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
            return session
        } catch (error: Exception) {
            session.close()
            throw error
        }
    }

    private fun buildControls(): View {
        val controls = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(8, 4, 8, 6)
            setBackgroundColor(0xDD0B1724.toInt())
        }
        val training = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        training.addView(makeButton("جندي", "button_popupRecruitment.png") {
            trainUnit(1007, "الجندي")
        }, weightedParams())
        training.addView(makeButton("عامل") {
            trainUnit(1001, "العامل")
        }, weightedParams())
        training.addView(makeButton("دبابة") {
            trainUnit(1002, "الدبابة")
        }, weightedParams())
        training.addView(makeButton("بازوكا") {
            trainUnit(1008, "البازوكا")
        }, weightedParams())

        val advancedUnits = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val unitOptions = listOf(
            "جنرال" to 1017L,
            "ناقل جنود" to 1010L,
            "طائرة" to 1015L,
            "ميك" to 1287L,
            "سفينة" to 1019L,
            "مروحية" to 1027L,
            "جيب بازوكا" to 1006L
        )
        unitOptions.forEach { (label, definitionId) ->
            advancedUnits.addView(
                makeButton(label, "button_popupRecruitment.png") {
                    trainUnit(definitionId, label)
                },
                LinearLayout.LayoutParams(
                    (104 * resources.displayMetrics.density).toInt(),
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    marginStart = 3
                    marginEnd = 3
                }
            )
        }
        val unitPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(advancedUnits)
        }

        val orders = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        orders.addView(makeButton("حركة") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else surface.setMoveMode(unitId)
        }, weightedParams())
        orders.addView(makeButton("هجوم") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else surface.setAttackMode(unitId)
        }, weightedParams())
        orders.addView(makeButton("إلغاء") { surface.cancelCommandMode() }, weightedParams())

        val construction = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        construction.addView(makeButton("بيت", "button_generic_openBuilding.png") {
            surface.setPlaceBuildingMode(1)
        }, weightedParams())
        construction.addView(makeButton("مصنع خشب", "button_generic_openBuilding.png") {
            surface.setPlaceBuildingMode(2)
        }, weightedParams())
        construction.addView(makeButton("مصنع نفط", "button_generic_openBuilding.png") {
            surface.setPlaceBuildingMode(3)
        }, weightedParams())
        construction.addView(makeButton("حفظ") { saveWorld() }, weightedParams())
        construction.addView(makeButton("استعادة") { restoreWorld() }, weightedParams())

        val advancedBuildings = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val buildingOptions = listOf(
            "مصنع صلب" to 4L,
            "مصنع ذهب" to 5L,
            "سوق" to 18L,
            "برج" to 22L,
            "مستشفى" to 28L,
            "أكاديمية" to 30L,
            "بيت II" to 47L,
            "مخبأ" to 50L,
            "حظيرة" to 37L,
            "حظيرة مروحية" to 54L,
            "مبنى الحلفاء" to 61L,
            "محطة نووية" to 89L,
            "شجرة تفاح" to 92L,
            "شجرة كمثرى" to 93L
        )
        buildingOptions.forEach { (label, definitionId) ->
            advancedBuildings.addView(
                makeButton(label, "button_generic_openBuilding.png") {
                    surface.setPlaceBuildingMode(definitionId)
                    status.text = "اختر مكان: $label"
                },
                LinearLayout.LayoutParams(
                    (104 * resources.displayMetrics.density).toInt(),
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply {
                    marginStart = 3
                    marginEnd = 3
                }
            )
        }
        val buildingPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(advancedBuildings)
        }

        controls.addView(training, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(unitPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(orders, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(construction, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        controls.addView(buildingPalette, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        return controls
    }

    private fun makeButton(
        label: String,
        originalUiAsset: String? = null,
        action: () -> Unit
    ): Button = Button(this).apply {
        text = label
        textSize = 10f
        isAllCaps = false
        setPadding(3, 3, 3, 3)
        originalUiAsset?.let { path ->
            NativeUiAssets.drawable(this@MainActivity, path)?.let { background = it }
        }
        setOnClickListener { action() }
    }

    private fun weightedParams() = LinearLayout.LayoutParams(
        0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f
    ).apply {
        marginStart = 2
        marginEnd = 2
    }

    private fun trainUnit(definitionId: Long, unitLabel: String) {
        try {
            while (nextSpawnCell < spawnCells.size) {
                val (x, y) = spawnCells[nextSpawnCell++]
                try {
                    val created = surface.spawnUnit(definitionId, x, y, 1)
                    selectedUnitId = created
                    status.text = "تم تدريب $unitLabel #$created"
                    return
                } catch (error: NativeGameCommandException) {
                    if (error.nativeStatus == -3 || error.nativeStatus == -2) continue
                    status.text = error.message ?: "تعذر تدريب الوحدة"
                    return
                }
            }
            status.text = "لا توجد خلية تدريب خالية"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تدريب الوحدة"
        }
    }

    private fun saveWorld() {
        try {
            File(filesDir, SAVE_FILE).writeBytes(surface.saveSession())
            status.text = "تم حفظ عالمك على الجهاز"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر حفظ العالم"
        }
    }

    private fun restoreWorld() {
        val file = File(filesDir, SAVE_FILE)
        if (!file.isFile) {
            status.text = "لا يوجد حفظ سابق"
            return
        }
        if (file.length() <= 0L || file.length() > 16L * 1024L * 1024L) {
            status.text = "ملف الحفظ فارغ أو أكبر من الحد المسموح"
            return
        }
        try {
            val restored = NativeGameSession.load(file.readBytes())
            gameSession = restored
            selectedUnitId = null
            nextSpawnCell = 0
            surface.replaceSession(restored)
            status.text = "تم استعادة العالم؛ درّب وحدة لإصدار الأوامر"
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر استعادة العالم"
        }
    }

    override fun onResume() {
        super.onResume()
        surface.onResume()
    }

    override fun onPause() {
        surface.onPause()
        // Persist the current Rust world whenever Android backgrounds the Activity.
        runCatching {
            if (::surface.isInitialized && ::gameSession.isInitialized) {
                File(filesDir, SAVE_FILE).writeBytes(surface.saveSession())
            }
        }.onFailure { error ->
            if (::status.isInitialized) {
                status.text = error.message ?: "تعذر حفظ العالم تلقائياً"
            }
        }
        super.onPause()
    }

    override fun onDestroy() {
        if (::gameSession.isInitialized) gameSession.close()
        super.onDestroy()
    }

    private companion object {
        const val SAVE_FILE = "socialwars-native-world.json"
    }
}
