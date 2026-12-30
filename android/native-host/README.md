# Social Wars native Android host

This is the first Android platform host for the independent Rust engine. It is deliberately
separate from the preserved Ruffle client and does not replace or delete that fallback.

## Current host slice

- Landscape Android Activity with an immersive full-screen surface.
- OpenGL ES 2.0 renderer drawing an isometric 20×20 world from Rust scene snapshots, original SWF bitmaps, and supported vector-shape textures.
- Pan and pinch-zoom input.
- JNI bridge for the Rust gameplay session: catalogue building placement, unit training, move/attack orders, simulation ticks, JSON snapshots, and save/restore.
- Batched world-to-screen projection to avoid one JNI allocation per tile corner.
- ABI targets: `armeabi-v7a` and `arm64-v8a`.

The starter scene is built from the preserved 1.5.4 catalogue and now includes original resource
factories, market, hospital, command centre, garage, academy, hangars, turrets, bunker, nuclear
plant, allied building, and land/air/naval units. Rust scene snapshots supply entity IDs, source
sprite keys, coordinates, layer and footprint data; the renderer does not place sample anchors.
The 69-source set is selected in `android/native-engine/runtime-sprites.txt`. It now also includes the original prison, mind-control laboratory, heliport, red fortress, cash wonder, harbours, parliament, space station and enemy airport and all five original wall tiers, plus flamethrower, medic, engineer, mortar, additional infantry/tank generations, MegaTank, GunBot, MegaBot and truck. Each SWF has an
independent character-ID namespace and SHA-256 provenance. Bitmap and timeline manifests are
loaded per source; supported DefineShape fills/curves are rasterized to bounded native textures.
Atlas memory is capped at 12 million pixels globally, while vector rasterization is capped at
2.5 million pixels and 384 shape textures.

The scrollable building/unit palettes are collapsible to preserve map space. Each option
shows its exact corresponding original thumbnail from assets/thumbs, matched to the source SWF
key, and uses the original building/recruitment button art. The current curated runtime includes
69 sprite SWFs and 69 matched thumbnails, plus 42 selected UI/campaign images.

Twenty-four original projectile/impact/environment effects are extracted separately under the fx/ namespace:
bazooka, rifle/air bullets, tank missiles, laser, smoke, fire/electrical/blue explosions, nuclear impacts and water effects. Rust combat snapshots
carry the target world location and footprint; the renderer plays the matching one-shot SWF
timeline at the impact point. FX atlases and vector textures have smaller independent budgets so
they cannot consume the building/unit texture allocation.

The selected original audio pack contains 21 MP3s (about 3.28 MiB): interface clicks,
construction/resource collection, unit voice acknowledgements, bullets, missiles, anti-tank,
robot-laser and destruction sounds, plus the original background and battle tracks. Short effects
are played through SoundPool when a matching Rust combat event or UI action occurs. Background
and battle music are optional and cycle through off/background/battle modes. Audio files are
SHA-256 checked and copied lazily into app-private cache; the complete 140-file sound library is
not loaded into memory.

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

Only the curated 69-source SWF set and 42 selected original English UI/campaign images are packaged
from the much larger original asset collection. The full 862-SWF source set is about 357 MiB and is
not copied wholesale into the APK. The broader SWF catalogue extraction task remains opt-in.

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

### Native resource collection

The native host now exposes a **Collect** command. Tap the command, then tap a building footprint or its nearby rendered body. The Rust session resolves the building instance and applies only the original catalogue fields `collect`, `collect_type`, and `max_collects`. A zero `max_collects` value is treated as unlimited; positive values are enforced per placed building. Collection counters are saved, and older save payloads restore with a zero counter. Collection results return through the C ABI/JNI and refresh the resource HUD. Collection readiness uses the original `activation` interval in seconds, measured from building placement or the previous successful collection, and each successful collection awards the source `collect_xp` value. The placement/last-collection timestamp, per-building limit counter and world XP total are persisted. This remains manual collection after the cooldown; automatic background production queues, resource storage caps and level progression are not yet implemented.
