# Social Wars native Android host

This is the first Android platform host for the independent Rust engine. It is deliberately
separate from the preserved Ruffle client and does not replace or delete that fallback.

## Current host slice

- Landscape Android Activity with an immersive full-screen surface.
- OpenGL ES 2.0 renderer drawing an isometric 12×10 board and a curated set of extracted original Social Wars building/unit sprites.
- Pan and pinch-zoom input.
- JNI bridge to the Rust engine's validated camera projection and protocol-version functions.
- Batched world-to-screen projection to avoid one JNI allocation per tile corner.
- ABI targets: `armeabi-v7a` and `arm64-v8a`.

The six-source integration preview reads original SWF assets selected in
`android/native-engine/runtime-sprites.txt`: a house, command center, workshop, Red Tank,
soldier, and Avenger Mech. Each source is extracted into its own namespace so its local SWF
character IDs cannot collide with another file. A runtime catalog links the bitmap and timeline
manifests, validates their shared source SHA-256, and loads GLES2 atlas pages within a bounded
12-million-pixel runtime budget. Each timeline has its own playback clock. Preview anchors are
currently illustrative positions on the board; gameplay entities are not yet driving this renderer.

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

Only the curated six-source sprite set is packaged from the original asset collection. The other
historical SWFs remain outside the host package; broader catalog extraction stays opt-in.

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
