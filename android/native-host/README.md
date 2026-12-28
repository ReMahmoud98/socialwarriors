# Social Wars native Android host

This is the first Android platform host for the independent Rust engine. It is deliberately
separate from the preserved Ruffle client and does not replace or delete that fallback.

## Current host slice

- Landscape Android Activity with an immersive full-screen surface.
- OpenGL ES 2.0 renderer drawing an isometric 12×10 board and temporary building/unit markers.
- Pan and pinch-zoom input.
- JNI bridge to the Rust engine's validated camera projection and protocol-version functions.
- Batched world-to-screen projection to avoid one JNI allocation per tile corner.
- ABI targets: `armeabi-v7a` and `arm64-v8a`.

The visible markers are renderer smoke-preview geometry, not imported Social Wars art. The original
SWF bitmap and timeline manifests are not yet decoded into GPU textures. The next presentation
step is to implement the bounded PNG/JPEG pixel decoder, atlas upload, and timeline-driven sprite
draws, then replace preview markers with the extracted source assets.

## Toolchain

- Android Studio / Android Gradle Plugin 8.7.3
- Gradle 8.9
- Android SDK platform 35, NDK, and CMake 3.22.1
- JDK 17
- Rust stable with `armv7-linux-androideabi` and `aarch64-linux-android` targets
- `cargo-ndk`

From this directory, compile the Android host:

```sh
cargo install cargo-ndk --locked
rustup target add armv7-linux-androideabi aarch64-linux-android
gradle :app:compileDebugKotlin :app:externalNativeBuildDebug
```

For a manual Rust shared-library build, run from `android/native-engine/`:

```sh
cargo ndk -t armeabi-v7a -t arm64-v8a -o ../native-host/app/src/main/jniLibs build --release
```

The Gradle `preBuild` task invokes `cargo ndk` to place the two Rust shared libraries in
`app/src/main/jniLibs`. The command above compiles Kotlin and the C++/Rust native libraries; it
does not assemble an APK. APK packaging and device/emulator validation remain gated on explicit
approval.

No original game data is copied into this host module yet. The historical asset collection remains
outside the APK until the native asset package and texture pipeline are ready.

## Expanded SWF source catalog

The optional `extractSwfCatalog` Gradle task indexes a bounded batch of sprite SWFs
without executing ActionScript. Each source is written to a distinct namespace derived
from its relative path and a SHA-256 prefix; this is required because SWF character IDs
are local to each file and commonly collide. The task writes under
`app/build/generated/socialwars-swf-catalog` and is intentionally not a dependency
of `preBuild`, so it does not inflate the Android host build or package unreviewed assets.

Run it from this directory when a source-asset extraction pass is desired:

```sh
gradle :app:extractSwfCatalog
```

The default pass is capped at 24 source files, 32 MiB per input, and 512 MiB of
aggregate extracted output. The generated `catalog.json` records successful,
skipped, and failed sources, source hashes, bitmap counts, and nested-sprite counts.
