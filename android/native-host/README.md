# Social Wars native Android host

This is the first Android platform host for the independent Rust engine. It is deliberately
separate from the preserved Ruffle client and does not replace or delete that fallback.

## Current host slice

- Landscape Android Activity with an immersive full-screen surface.
- OpenGL ES 2.0 renderer drawing an isometric 20×20 world from Rust scene snapshots, original SWF bitmaps, and supported vector-shape textures.
- Pan and pinch-zoom input.
- Camera center is clamped to keep part of the 20×20 world visible at all supported zoom levels.
- Player movement/attack commands enforce ownership: enemy units cannot be controlled, and player units cannot target player-owned buildings.
- Building hit-testing routes move/worker/upgrade/collect actions to player-owned structures and attack actions to enemy/neutral structures.
- Animated bitmap and vector timeline draws reuse a bounded GLES vertex buffer and emit transformed sprite vertices without per-sprite corner arrays.
- Cached 20×20 board geometry with reusable GLES vertex buffers; camera projection is rebuilt only after pan, zoom, or surface resize.
- JNI bridge for the Rust gameplay session: catalogue building placement, unit training, move/attack orders, simulation ticks, JSON snapshots, and save/restore.
- Batched world-to-screen projection to avoid one JNI allocation per tile corner.
- ABI targets: `armeabi-v7a` and `arm64-v8a`.

The starter scene is built from the preserved 1.5.4 catalogue and now includes original resource
factories, market, hospital, command centre, garage, academy, hangars, turrets, bunker, nuclear
plant, allied building, and land/air/naval units. Rust scene snapshots supply entity IDs, source
sprite keys, coordinates, layer and footprint data; the renderer does not place sample anchors.
The 265-source set is selected in `android/native-engine/runtime-sprites.txt`, covering the original building, defence, factory, hangar, land/air/naval unit, and decoration catalogue subset. Each SWF has an
independent character-ID namespace and SHA-256 provenance. Bitmap and timeline manifests are
loaded per source; supported DefineShape fills/curves are rasterized to bounded native textures.
Atlas memory is capped at 12 million pixels globally, while vector rasterization is capped at
2.5 million pixels and 384 shape textures.

The scrollable building/unit palettes are collapsible to preserve map space. Each option
shows its exact corresponding original thumbnail from assets/thumbs, matched to the source SWF
key, and uses the original building/recruitment button art. The current curated runtime includes
265 sprite SWFs and 264 source-matched thumbnails, plus 42 selected UI/campaign images.

Twenty-four original projectile/impact/environment effects are extracted separately under the fx/ namespace:
bazooka, rifle/air bullets, tank missiles, laser, smoke, fire/electrical/blue explosions, nuclear impacts and water effects. Rust combat snapshots
carry the target world location and footprint; the renderer plays the matching one-shot SWF
timeline at the impact point. FX atlases and vector textures have smaller independent budgets so
they cannot consume the building/unit texture allocation.

The original audio pack now contains all 140 MP3s (about 5.8 MB): interface, unit voices,
construction, combat effects, and the original background and battle tracks. Common effects are
preloaded into SoundPool; other catalogue sounds are verified and loaded on demand when a matching
combat event or UI action requests them. A 36-sample least-recently-used SoundPool cache bounds
decoded effect memory; evicted sounds can be verified and loaded again when requested. Background
and battle music are optional and cycle through off/background/battle modes. Audio files are
SHA-256 checked and copied lazily into app-private cache.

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

The Goals panel also displays lifetime resource collection, completed training, tree harvest, combat statistics, and the persistent empire name action for Goal 31. The Goals panel also shows the number of additional land plots imported from the legacy map; buying new plots in the native world is still pending. The native controls expose catalogue-backed building placement and unit training, single-unit and 2–16-unit group movement (with visible multi-selection), persistent empire naming, move/attack orders, resource collection, worker shift assignment and claiming, building relocation and upgrades, inventory and upgrade views, building/production status, population information, interface scaling, sound/music preferences with independent persisted effect/music volume controls, and app-private save/restore. Successful player actions schedule automatic saves; backgrounding performs an immediate atomic save. This is a first playable-slice implementation, not full Social Wars parity.
A 14-technology Research Lab and 12-stage offline campaign are implemented in the native slice; complete original campaign/quest content and source-parity tuning, automatic production, verified storage-cap formula parity, full legacy profile/map migration, full asset parity, and physical-device validation remain open.

The curated runtime package currently selects 265 SWF sources, 264 matching thumbnails, and 42 original English UI/campaign images from the much larger original asset collection. The full 862-SWF source set is about 357 MiB and is not copied wholesale into the APK. Broader catalog extraction remains opt-in and is not part of `preBuild`.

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

The native host exposes a **Collect** command. The Rust session applies the original `collect`, `collect_type`, `max_collects`, `activation`, and `collect_xp` fields, checks the cooldown and finite per-building limit, updates resources with checked arithmetic, and persists collection timestamps/counters. The native session also imports the original 100-level table and grants supported action XP and one-time level rewards. Worker production uses the source `COLLECT_MINUTES` and `COLLECT_MULTIPLIER` schedule; jobs survive save/restore and can be claimed once their timer finishes. Collection itself remains a manual player action. Exact silo/depot storage caps and automatic background accumulation remain open.
