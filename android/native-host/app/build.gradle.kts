plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.socialwars.nativehost"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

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
    workingDir = rootProject.projectDir
    commandLine(
        "cargo", "ndk",
        "-t", "armeabi-v7a",
        "-t", "arm64-v8a",
        "-o", "app/src/main/jniLibs",
        "build",
        "--manifest-path", "../native-engine/Cargo.toml",
        "--release"
    )
    inputs.files(rootProject.file("../native-engine/src"), rootProject.file("../native-engine/Cargo.toml"))
    outputs.dir("src/main/jniLibs")
}

tasks.named("preBuild").configure { dependsOn(buildRustNative) }
tasks.configureEach {
    if (name.startsWith("configureCMake")) dependsOn(buildRustNative)
}
