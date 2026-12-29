# Social Wars native Android host

This is the first Android platform host for the independent Rust engine. It is deliberately
separate from the preserved Ruffle client and does not replace or delete that fallback.

## Current host slice

- Landscape Android Activity with an immersive full-screen surface.
- OpenGL ES 2.0 renderer drawing an isometric 12×12 world from the Rust session scene snapshot and curated original Social Wars sprites.
- Pan and pinch-zoom input.
- JNI bridge for the Rust gameplay session: catalogue building placement, unit training, move/attack orders, simulation ticks, JSON snapshots, and save/restore.
- Batched world-to-screen projection to avoid one JNI allocation per tile corner.
- ABI targets: `armeabi-v7a` and `arm64-v8a`.

The current native scene is created from the preserved 1.5.4 catalogue. It starts with a House,
Command Center, Workshop, Red Tank, Soldier, and Avenger Mech. Rust scene snapshots supply the
entity IDs, source sprite keys, positions, layers, and building footprints; the renderer no longer
assigns fixed sample anchors. The six-source asset package is selected in
`android/native-engine/runtime-sprites.txt`. Each SWF has a separate character-ID namespace and
source hash, and each nested timeline advances on its own clock. Atlas memory is capped at
12 million pixels across the runtime set.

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

The minimal control bar supports placing a House on a selected grid cell, training a Soldier,
issuing a move order by tapping a destination, issuing an attack order by tapping within a building
footprint, a live resource HUD driven by native snapshots, manual save/restore, startup recovery of the previous world, and automatic persistence when the
Activity enters the background, all using app-private storage.
This is a first playable-slice implementation, not a claim of full Social Wars parity.
Production/research, placement-mode UI, full effects/audio, original profile migration, and
physical-device validation remain open.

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
