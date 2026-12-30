plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.socialwars.nativehost"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    defaultConfig {
        applicationId = "com.socialwars.nativehost"
        minSdk = 23
        targetSdk = 28
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += listOf("armeabi-v7a", "arm64-v8a") }
        externalNativeBuild {
            cmake { cppFlags += listOf("-std=c++17", "-Wall", "-Wextra") }
        }
    }

    buildTypes {
        debug { isMinifyEnabled = false }
        release { isMinifyEnabled = false }
    }

    externalNativeBuild {
        cmake { path = file("src/main/cpp/CMakeLists.txt"); version = "3.22.1" }
    }

    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")
    sourceSets["main"].assets.srcDir(layout.buildDirectory.dir("generated/socialwars-runtime-assets"))
}

val buildRustNative by tasks.registering(Exec::class) {
    workingDir = rootProject.file("../native-engine")
    commandLine(
        "cargo", "ndk",
        "-t", "armeabi-v7a",
        "-t", "arm64-v8a",
        "-o", "../native-host/app/src/main/jniLibs",
        "build",
        "--release"
    )
    inputs.files(
        rootProject.file("../native-engine/src"),
        rootProject.file("../native-engine/Cargo.toml"),
        rootProject.file("../../config")
    )
    outputs.dir("src/main/jniLibs")
}


val extractMechBitmaps by tasks.registering(Exec::class) {
    val extractor = rootProject.file("../native-engine/tools/swf_extract_bitmaps.py")
    val source = rootProject.file("../../assets/sprites/1287_avenger_mech.swf")
    val outputDir = layout.projectDirectory.dir("src/main/assets/socialwars/bitmaps").asFile
    commandLine("python3", extractor.absolutePath, source.absolutePath, "--output", outputDir.absolutePath)
    inputs.file(extractor)
    inputs.file(source)
    outputs.dir(outputDir)
}

val extractMechTimeline by tasks.registering(Exec::class) {
    val extractor = rootProject.file("../native-engine/tools/swf_timeline.py")
    val source = rootProject.file("../../assets/sprites/1287_avenger_mech.swf")
    val outputFile = layout.projectDirectory.file("src/main/assets/socialwars/timelines/avenger_mech.json").asFile
    commandLine("python3", extractor.absolutePath, source.absolutePath, "--output", outputFile.absolutePath)
    inputs.file(extractor)
    inputs.file(source)
    outputs.file(outputFile)
}


/**
 * Optional broad source-asset pass. Kept separate from preBuild so normal host
 * compilation stays small and does not silently package hundreds of SWF assets.
 */
val extractSwfCatalog by tasks.registering(Exec::class) {
    val extractor = rootProject.file("../native-engine/tools/swf_batch_extract.py")
    val sourceDir = rootProject.file("../../assets/sprites")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-swf-catalog").get().asFile
    commandLine(
        "python3", extractor.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--max-files", "24",
        "--max-source-bytes", (32 * 1024 * 1024).toString(),
        "--max-output-bytes", (512 * 1024 * 1024).toString()
    )
    inputs.file(extractor)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}



/**
 * Packages the explicit source build-store and trainable-unit SWFs as namespaced native
 * runtime assets. The include list prevents accidental extraction of the full 862-file set.
 */
val extractRuntimeSprites by tasks.registering(Exec::class) {
    val extractor = rootProject.file("../native-engine/tools/swf_batch_extract.py")
    val bitmapExtractor = rootProject.file("../native-engine/tools/swf_extract_bitmaps.py")
    val timelineExtractor = rootProject.file("../native-engine/tools/swf_timeline.py")
    val shapeExtractor = rootProject.file("../native-engine/tools/swf_extract_shapes.py")
    val includeList = rootProject.file("../native-engine/runtime-sprites.txt")
    val sourceDir = rootProject.file("../../assets/sprites")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-runtime-assets/socialwars/sprite_catalog").get().asFile
    commandLine(
        "python3", extractor.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--include-list", includeList.absolutePath,
        "--max-files", "265",
        "--max-source-bytes", (32 * 1024 * 1024).toString(),
        "--max-output-bytes", (160 * 1024 * 1024).toString()
    )
    inputs.files(extractor, bitmapExtractor, timelineExtractor, shapeExtractor)
    inputs.file(includeList)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}


/**
 * Copies a small, explicit set of original Social Wars UI and campaign images.
 * The generated pack remains separate from the original source tree.
 */
val packageOriginalUiAssets by tasks.registering(Exec::class) {
    val packager = rootProject.file("../native-engine/tools/package_ui_assets.py")
    val includeList = rootProject.file("../native-engine/runtime-ui-assets.txt")
    val sourceDir = rootProject.file("../../assets/images/en")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-runtime-assets/socialwars/ui").get().asFile
    commandLine(
        "python3", packager.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--include-list", includeList.absolutePath
    )
    inputs.file(packager)
    inputs.file(includeList)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}


/**
 * Packages an explicit set of original Social Wars MP3 UI/combat sounds.
 */
val packageOriginalAudioAssets by tasks.registering(Exec::class) {
    val packager = rootProject.file("../native-engine/tools/package_audio_assets.py")
    val includeList = rootProject.file("../native-engine/runtime-audio-assets.txt")
    val sourceDir = rootProject.file("../../assets/sounds")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-runtime-assets/socialwars/audio").get().asFile
    commandLine(
        "python3", packager.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--include-list", includeList.absolutePath
    )
    inputs.file(packager)
    inputs.file(includeList)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}

/**
 * Extracts a small original combat-FX set into an independent fx/ namespace.
 */
val extractRuntimeFx by tasks.registering(Exec::class) {
    val extractor = rootProject.file("../native-engine/tools/swf_batch_extract.py")
    val includeList = rootProject.file("../native-engine/runtime-fx.txt")
    val sourceDir = rootProject.file("../../assets/fx")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-runtime-assets/socialwars/fx_catalog").get().asFile
    commandLine(
        "python3", extractor.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--include-list", includeList.absolutePath,
        "--sprite-key-prefix", "fx",
        "--max-files", "24",
        "--max-source-bytes", (16 * 1024 * 1024).toString(),
        "--max-output-bytes", (32 * 1024 * 1024).toString()
    )
    inputs.files(
        extractor,
        rootProject.file("../native-engine/tools/swf_extract_bitmaps.py"),
        rootProject.file("../native-engine/tools/swf_extract_shapes.py"),
        rootProject.file("../native-engine/tools/swf_timeline.py")
    )
    inputs.file(includeList)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}

/**
 * Packages thumbnails matching every selected original SWF source. These are used in
 * the native building/unit palettes and remain separate from the full historical thumb set.
 */
val packageOriginalSpriteThumbnails by tasks.registering(Exec::class) {
    val packager = rootProject.file("../native-engine/tools/package_ui_assets.py")
    val includeList = rootProject.file("../native-engine/runtime-sprite-thumbnails.txt")
    val sourceDir = rootProject.file("../../assets/thumbs")
    val outputDir = layout.buildDirectory.dir("generated/socialwars-runtime-assets/socialwars/sprite-thumbnails").get().asFile
    commandLine(
        "python3", packager.absolutePath,
        "--source", sourceDir.absolutePath,
        "--output", outputDir.absolutePath,
        "--include-list", includeList.absolutePath
    )
    inputs.file(packager)
    inputs.file(includeList)
    inputs.dir(sourceDir)
    outputs.dir(outputDir)
}

tasks.named("preBuild").configure {
    dependsOn(
        buildRustNative, extractMechBitmaps, extractMechTimeline,
        extractRuntimeSprites, extractRuntimeFx,
        packageOriginalUiAssets, packageOriginalSpriteThumbnails, packageOriginalAudioAssets
    )
}
tasks.configureEach {
    if (name.startsWith("configureCMake")) dependsOn(buildRustNative)
}
