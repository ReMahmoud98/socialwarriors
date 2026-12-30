package com.socialwars.nativehost

import android.app.Activity
import android.app.AlertDialog
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.ImageView
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.HorizontalScrollView
import android.widget.ScrollView
import android.widget.TextView
import java.io.File

class MainActivity : Activity() {
    private lateinit var surface: SocialWarsSurface
    private lateinit var gameSession: NativeGameSession
    private lateinit var audio: NativeAudioAssets
    private lateinit var status: TextView
    private lateinit var resourcesHud: LinearLayout
    private lateinit var experienceValueView: TextView
    private val resourceValueViews = ArrayList<TextView>(5)
    private var selectedUnitId: Long? = null
    private var nextSpawnCell = 0
    private var musicMode = 0
    private var restoredAtStartup = false
    private var startupSaveRejected = false

    private val spawnCells = (0..19).flatMap { y ->
        (0..19).map { x -> x to y }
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
        audio = NativeAudioAssets(this)
        surface = SocialWarsSurface(this, gameSession)
        surface.onCombatSound = { soundName -> audio.play(soundName) }
        surface.onUnitSelected = { instanceId ->
            selectedUnitId = instanceId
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
        surface.onCommandFeedback = { message ->
            status.text = message
            when {
                message.startsWith("تم وضع المبنى") -> audio.play("construcc.mp3")
                message.startsWith("تم إصدار أمر الحركة") -> audio.play("100_enabled2.mp3")
                message.startsWith("تم إصدار أمر الهجوم") -> audio.play("RobotShot1.mp3")
                message.startsWith("تم تحصيل") -> audio.play("collect.mp3")
            }
        }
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
        if (amounts.size >= resourceValueViews.size + 1) {
            resourceValueViews.forEachIndexed { index, view ->
                view.text = amounts[index].toString()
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
        val controls = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(6, 3, 6, 5)
            setBackgroundColor(0xDD0B1724.toInt())
        }

        val trainingItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val unitOptions = listOf(
            Triple("جندي", 1007L, "button_popupRecruitment.png"),
            Triple("عامل", 1001L, "button_popupRecruitment.png"),
            Triple("دبابة", 1002L, "button_popupRecruitment.png"),
            Triple("بازوكا", 1008L, "button_popupRecruitment.png"),
            Triple("جنرال", 1017L, "button_popupRecruitment.png"),
            Triple("ناقل", 1010L, "button_popupRecruitment.png"),
            Triple("طائرة", 1015L, "button_popupRecruitment.png"),
            Triple("ميك", 1287L, "button_popupRoboticCenter.png"),
            Triple("سفينة", 1019L, "button_popupRecruitment.png"),
            Triple("مروحية", 1027L, "button_popupRecruitment.png"),
            Triple("جيب", 1006L, "button_popupRecruitment.png"),
            Triple("Reptile", 1245L, "button_popupRoboticCenter.png"),
            Triple("قاذف لهب", 1046L, "button_popupRecruitment.png"),
            Triple("مسعف", 1050L, "button_popupRecruitment.png"),
            Triple("مهندس", 1051L, "button_popupRecruitment.png"),
            Triple("هاون", 1060L, "button_popupRecruitment.png"),
            Triple("سكارليت", 1009L, "button_popupRecruitment.png"),
            Triple("جندي II", 1020L, "button_popupRecruitment.png"),
            Triple("جندي III", 1021L, "button_popupRecruitment.png"),
            Triple("دبابة ثقيلة", 1016L, "button_popupRecruitment.png"),
            Triple("ميغا تانك", 1037L, "button_popupRecruitment.png"),
            Triple("GunBot", 1061L, "button_popupRoboticCenter.png"),
            Triple("MegaBot", 1062L, "button_popupRoboticCenter.png"),
            Triple("شاحنة", 1013L, "button_popupRecruitment.png")
        )
        val unitSpriteKeys = mapOf(
            1007L to "1007_soldier_1_m",
            1001L to "1001_worker_m",
            1002L to "1002_Red_Tank_m",
            1008L to "1008_bazooka_1_m",
            1017L to "1017_good_boy",
            1010L to "1010_apc_m",
            1015L to "1015_aircraft_1_m",
            1287L to "1287_avenger_mech",
            1019L to "1019_ship_m2",
            1027L to "1027_helicopter_1_m",
            1006L to "1006_red_bazooka_jeep_m",
            1245L to "1245_reptile_gun",
            1046L to "1046_flamethrower_m",
            1050L to "1050_medic_m",
            1051L to "1051_mechanic_m",
            1060L to "1060_mortar_m",
            1009L to "1009_good_girl_m",
            1020L to "1020_soldier_2_m",
            1021L to "1021_soldier_3_m",
            1016L to "1016_cannon_1_m",
            1037L to "1037_megatank",
            1061L to "1061_baby_robot_m",
            1062L to "1062_bumblebee_m",
            1013L to "1013_truck_1_m"
        )
        unitOptions.forEach { (label, definitionId, assetPath) ->
            trainingItems.addView(
                paletteButton(label, assetPath, unitSpriteKeys[definitionId].orEmpty()) {
                    trainUnit(definitionId, label)
                }
            )
        }
        val trainingPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
            addView(trainingItems)
        }

        val buildingItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val buildingOptions = listOf(
            Triple("بيت", 1L, "button_generic_openBuilding.png"),
            Triple("خشب", 2L, "button_generic_openBuilding.png"),
            Triple("نفط", 3L, "button_generic_openBuilding.png"),
            Triple("صلب", 4L, "button_generic_openBuilding.png"),
            Triple("ذهب", 5L, "button_generic_openBuilding.png"),
            Triple("سوق", 18L, "button_generic_openBuilding.png"),
            Triple("برج", 22L, "button_generic_openBuilding.png"),
            Triple("مستشفى", 28L, "button_generic_openBuilding.png"),
            Triple("أكاديمية", 30L, "button_popupRecruitment.png"),
            Triple("بيت II", 47L, "button_generic_openBuilding.png"),
            Triple("مخبأ", 50L, "button_generic_openBuilding.png"),
            Triple("حظيرة", 37L, "button_popupDragonCenter.png"),
            Triple("مروحية", 54L, "button_popupDragonCenter.png"),
            Triple("حلفاء", 61L, "button_offerBuilding_10061_redBaron_button.png"),
            Triple("نووي", 89L, "button_popupRoboticCenter.png"),
            Triple("تفاح", 92L, "button_generic_openBuilding.png"),
            Triple("كمثرى", 93L, "button_generic_openBuilding.png"),
            Triple("Stoneage", 66L, "button_popupRoboticCenter.png"),
            Triple("عنب", 108L, "button_generic_openBuilding.png"),
            Triple("ذرة", 109L, "button_generic_openBuilding.png"),
            Triple("قاذف", 128L, "button_popupRoboticCenter.png"),
            Triple("ميداني", 134L, "button_generic_openBuilding.png"),
            Triple("Skylander", 168L, "button_popupDragonCenter.png"),
            Triple("Reptile Academy", 283L, "button_popupRoboticCenter.png"),
            Triple("Assault", 10051L, "button_popupRoboticCenter.png"),
            Triple("Spider Bot", 10053L, "button_popupRoboticCenter.png"),
            Triple("Skyscraper", 252L, "button_generic_openBuilding.png"),
            Triple("سجن", 19L, "button_generic_openBuilding.png"),
            Triple("مختبر تحكم", 118L, "button_popupRoboticCenter.png"),
            Triple("مهبط طائرات", 122L, "button_popupDragonCenter.png"),
            Triple("قلعة حمراء", 123L, "button_generic_openBuilding.png"),
            Triple("Cash Wonder", 176L, "button_generic_openBuilding.png"),
            Triple("ميناء Orc", 203L, "button_generic_openBuilding.png"),
            Triple("برلمان", 253L, "button_generic_openBuilding.png"),
            Triple("ميناء صغير", 907L, "button_generic_openBuilding.png"),
            Triple("ميناء", 908L, "button_generic_openBuilding.png"),
            Triple("محطة فضاء", 909L, "button_generic_openBuilding.png"),
            Triple("مطار الخصم", 126L, "button_generic_openBuilding.png"),
            Triple("جدار I", 23L, "button_generic_openBuilding.png"),
            Triple("جدار II", 24L, "button_generic_openBuilding.png"),
            Triple("جدار III", 25L, "button_generic_openBuilding.png"),
            Triple("جدار IV", 78L, "button_generic_openBuilding.png"),
            Triple("جدار V", 79L, "button_generic_openBuilding.png")
        )
        val buildingSpriteKeys = mapOf(
            1L to "0001_house_1_m",
            2L to "0002_depot_wood_1_m",
            3L to "0003_depot_oil_1_m",
            4L to "0004_depot_steel_1_m",
            5L to "0005_depot_gold_1_m",
            18L to "0018_market_1_m",
            22L to "0022_tower_1_m",
            28L to "0028_hospital_1_m",
            30L to "0030_academy_1_m",
            47L to "0047_house_2_m",
            50L to "0050_bunker_1_m",
            37L to "0037_hangar_1_m",
            54L to "0054_copter_hangar_1_m",
            61L to "0061_allies_building_m",
            89L to "0089_nuclear_plant_m",
            92L to "0092_apple_tree_m",
            93L to "0093_pear_tree_m",
            66L to "0066_stoneage_marvel_m",
            108L to "0108_grape_field_m",
            109L to "0109_corn_field_m",
            128L to "0128_rocket_launcher_m",
            134L to "0134_field_hospital_m",
            168L to "0168_skylander_hangar_m",
            283L to "283_reptile_gun_hangar",
            10051L to "10051_chained_assault_pack",
            10053L to "10053_chained_spider_bot",
            252L to "252_skyscraper",
            19L to "0019_prision_m",
            118L to "0118_laboratory_m",
            122L to "0122_helipuerto_m",
            123L to "0123_red_fortress_m",
            176L to "0176_maravilla_m",
            203L to "0203_orc_harbour",
            253L to "253_parliament",
            907L to "10007_port_1",
            908L to "10008_harbour",
            909L to "0199_space_station",
            126L to "0126_enemy_airport_m",
            23L to "0023_wall_1_m",
            24L to "0024_wall_2_m",
            25L to "0025_wall_3_m",
            78L to "0078_wall_4_m",
            79L to "0079_wall_5_m"
        )
        buildingOptions.forEach { (label, definitionId, assetPath) ->
            buildingItems.addView(
                paletteButton(label, assetPath, buildingSpriteKeys[definitionId].orEmpty()) {
                    if (surface.setPlaceBuildingMode(definitionId)) {
                        status.text = "اختر مكان: $label"
                    }
                }
            )
        }
        val buildingPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
            addView(buildingItems)
        }

        val workerPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
        }
        val economyPalette = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            visibility = View.GONE
        }
        var openPalette = 0
        fun togglePalette(requested: Int) {
            openPalette = if (openPalette == requested) 0 else requested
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
        val workerShiftOptions = listOf(
            "5د ×0.25" to 0,
            "1س ×1" to 1,
            "4س ×2" to 2,
            "8س ×3" to 3
        )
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
        workerItems.addView(makeButton("استلام") {
            val workerId = selectedUnitId
            if (workerId == null) status.text = "حدد العامل الذي انتهت مهمته"
            else {
                togglePalette(0)
                surface.claimWorkerProduction(workerId)
            }
        }, weightedParams())
        workerPalette.addView(workerItems)

        val economyItems = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        economyItems.addView(makeButton("المخزون") {
            togglePalette(0)
            showInventoryDialog()
        }, weightedParams())
        economyItems.addView(makeButton("ترقيات") {
            togglePalette(0)
            showUpgradeDialog()
        }, weightedParams())
        economyPalette.addView(economyItems)

        val commands = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        commands.addView(makeButton("وحدات", "button_popupRecruitment.png") {
            togglePalette(1)
        }, weightedParams())
        commands.addView(makeButton("مباني", "button_generic_openBuilding.png") {
            togglePalette(2)
        }, weightedParams())
        commands.addView(makeButton("عمال") {
            togglePalette(3)
        }, weightedParams())
        commands.addView(makeButton("اقتصاد") {
            togglePalette(4)
        }, weightedParams())
        commands.addView(makeButton("حركة") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else {
                togglePalette(0)
                surface.setMoveMode(unitId)
            }
        }, weightedParams())
        commands.addView(makeButton("هجوم") {
            val unitId = selectedUnitId
            if (unitId == null) status.text = "درّب وحدة أولاً"
            else {
                togglePalette(0)
                surface.setAttackMode(unitId)
            }
        }, weightedParams())
        commands.addView(makeButton("تحصيل") {
            togglePalette(0)
            surface.setCollectMode()
        }, weightedParams())
        commands.addView(makeButton("ترقية") {
            togglePalette(0)
            showUpgradeDialog()
        }, weightedParams())
        commands.addView(makeButton("إلغاء") {
            togglePalette(0)
            surface.cancelCommandMode()
        }, weightedParams())
        commands.addView(makeButton("موسيقى") { toggleMusic() }, weightedParams())
        commands.addView(makeButton("حفظ") { saveWorld() }, weightedParams())
        commands.addView(makeButton("استعادة") { restoreWorld() }, weightedParams())

        controls.addView(commands, LinearLayout.LayoutParams(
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

    private fun showInventoryDialog() {
        try {
            val snapshot = org.json.JSONObject(gameSession.snapshotJson())
            val inventory = snapshot.optJSONObject("inventory")
            val names = snapshot.optJSONObject("inventory_item_names")
            val ids = ArrayList<Long>()
            if (inventory != null) {
                val keys = inventory.keys()
                while (keys.hasNext()) keys.next().toLongOrNull()?.let(ids::add)
            }
            ids.sort()
            val content = if (ids.isEmpty()) {
                "لا توجد عناصر في المخزون حالياً."
            } else {
                ids.joinToString("\n\n") { itemId ->
                    val key = itemId.toString()
                    val name = names?.optString(key)?.takeIf { it.isNotBlank() }
                        ?: "عنصر $itemId"
                    "$name\nالكمية: ${inventory?.optInt(key, 0) ?: 0}  •  ID: $itemId"
                }
            }
            val body = TextView(this).apply {
                text = content
                textSize = 15f
                setTextColor(0xFFE8F0F7.toInt())
                setPadding(18, 14, 18, 14)
            }
            val scroll = ScrollView(this).apply { addView(body) }
            AlertDialog.Builder(this)
                .setTitle("مخزون الإمبراطورية")
                .setView(scroll)
                .setPositiveButton("إغلاق", null)
                .show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر فتح المخزون"
        }
    }

    private fun showUpgradeDialog() {
        try {
            val snapshot = org.json.JSONObject(gameSession.snapshotJson())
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
            val targetNames = ArrayList<String>(options.length())
            for (index in 0 until options.length()) {
                val option = options.getJSONObject(index)
                val sourceId = option.optLong("source_instance_id")
                val targetName = option.optString("target_name", "ترقية")
                sourceIds[index] = sourceId
                targetNames.add(targetName)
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
                labels.add(
                    "مبنى #$sourceId → $targetName\n" +
                        "التكلفة: ${costText.ifBlank { "بدون موارد" }}\n" +
                        "المتطلبات: $requiredText\n" +
                        "الحالة: $state"
                )
            }
            AlertDialog.Builder(this)
                .setTitle("ترقيات المباني")
                .setItems(labels.toTypedArray()) { _, index ->
                    if (!ready[index]) {
                        status.text = "لا يمكن تنفيذ هذه الترقية؛ راجع المستوى والموارد والعناصر والعامل."
                    } else {
                        try {
                            val targetId = gameSession.upgradeBuilding(sourceIds[index])
                            status.text = "بدأت ترقية المبنى إلى $targetId"
                            audio.play("construcc.mp3")
                        } catch (error: Exception) {
                            status.text = error.message ?: "تعذر تنفيذ الترقية"
                        }
                    }
                }
                .setNegativeButton("إغلاق", null)
                .show()
        } catch (error: Exception) {
            status.text = error.message ?: "تعذر تحميل ترقيات المباني"
        }
    }

    private fun paletteButton(
        label: String,
        originalUiAsset: String,
        spriteKey: String,
        action: () -> Unit
    ): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER
        setPadding(3, 2, 3, 2)
        val thumbnail = ImageView(this@MainActivity).apply {
            NativeUiAssets.spriteThumbnail(this@MainActivity, spriteKey)?.let {
                setImageDrawable(it)
            }
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = label
            setBackgroundColor(0x550B1724)
        }
        addView(thumbnail, LinearLayout.LayoutParams(
            (100 * resources.displayMetrics.density).toInt(),
            (58 * resources.displayMetrics.density).toInt()
        ))
        addView(makeButton(label, originalUiAsset, action), LinearLayout.LayoutParams(
            (104 * resources.displayMetrics.density).toInt(),
            LinearLayout.LayoutParams.WRAP_CONTENT
        ))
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
        setOnClickListener {
            audio.play("click1.mp3")
            action()
        }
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

    private fun toggleMusic() {
        musicMode = (musicMode + 1) % 3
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
        if (::audio.isInitialized) audio.resumeAfterForeground()
    }

    override fun onPause() {
        if (::audio.isInitialized) audio.pauseForBackground()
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
        if (::audio.isInitialized) audio.close()
        if (::gameSession.isInitialized) gameSession.close()
        super.onDestroy()
    }

    private companion object {
        const val SAVE_FILE = "socialwars-native-world.json"
    }
}
