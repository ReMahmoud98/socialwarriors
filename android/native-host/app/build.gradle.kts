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
    inputs.files(rootProject.file("../native-engine/src"), rootProject.file("../native-engine/Cargo.toml"))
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

tasks.named("preBuild").configure {
    dependsOn(buildRustNative, extractMechBitmaps, extractMechTimeline)
}
tasks.configureEach {
    if (name.startsWith("configureCMake")) dependsOn(buildRustNative)
}
