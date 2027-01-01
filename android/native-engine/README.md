# Social Wars Native Engine

This is the beginning of a clean-room **gameplay/runtime implementation**, not a wrapper around a
third-party game engine. It does not load or execute SWF bytecode and does not link Ruffle,
Flash, Unity, Godot, or Unreal.

The existing preservation client remains untouched as a reference and fallback while this engine
is developed. The existing `offline-core` continues to own legacy save compatibility until the
native model can import/export the required data safely.

## Current foundation

- Strongly typed world, grid, resource, building, and unit models.
- Deterministic instance IDs and simulation ticks.
- Bounds, occupied-cell, and resource checks for building placement.
- Unit spawning, deterministic building damage resolution, and bounded A* pathfinding around building footprints.
- Renderer-neutral scene extraction with stable depth ordering and sprite keys.
- Isometric camera projection, pan/zoom handling, conservative viewport culling, sprite-size validation, and stable draw-command ordering for the future OpenGL ES host.
- A documented C ABI (`include/social_wars_native_engine.h`) for protocol negotiation, validated camera projection, manifest validation, and atlas layout export.
- An Android host in `../native-host/` with a landscape Activity, OpenGL ES 2.0 isometric 20×20 world renderer, pan/pinch zoom, a JNI-backed persistent Rust session, and app-private save/restore. It renders a curated set of extracted original sprites, supported vector fills, and nested timelines. This is a source-level playable slice, not yet validated on physical Android devices.
- Native Rust manifest loaders that validate bitmap IDs, dimensions, provenance hashes, alpha references, safe relative paths, sprite IDs, frame sequences, and placement/removal event structure before the renderer consumes them.
- A deterministic, padding-aware multi-page texture-atlas planner with power-of-two pages and per-character source/alpha metadata. The Android host now decodes selected bitmap assets, builds per-source atlases, validates source hashes, uploads textures, and draws supported bitmap/vector content through GLES2. The C ABI retains manifest validation and atlas-layout export.
- Import of the original base catalogue and its five ordered preservation patches: 470 building definitions and 429 unit definitions.
- Versioned native world saves with structural, overlap, bounds, and resource validation.
- A standard-library asset inventory tool that records hashes and SWF compression/version/frame metadata.
- A non-executing SWF structural inspector for FWS/CWS/ZWS headers, nested sprite timelines, tag counts, and bitmap/shape/font/sound references. It indexes ActionScript tags but never runs them.
- A bounded SWF bitmap extractor for FWS/CWS/ZWS: JPEG2/JPEG3/JPEG4 payloads, lossless format 3/4/5 images, validated JPEG dimensions, grayscale alpha PNGs, and source-hash manifests. ActionScript is never executed.
- A bounded SWF vector-shape extractor for DefineShape/2/3/4, solid/gradient/bitmap fill metadata, line styles, twip bounds, straight edges, and quadratic curves; it emits per-source provenance manifests without executing ActionScript.
- A bounded original UI image packager that copies an explicit allow-list of original images with SHA-256 manifests, rejecting unsafe paths, unsupported extensions, oversized files and oversized output.
- A non-executing timeline extractor for root movies and nested sprites, including frame labels, PlaceObject2/3 character placements and transforms, color transforms, and RemoveObject2 events. PlaceObject3 filter and clip-action payloads are preserved as opaque lengths, not executed.
- Synthetic SWF parser tests covering uncompressed and zlib files, nested sprites, malformed lengths, and invalid signatures.
- Synthetic bitmap-extraction tests for JPEG2/JPEG3 alpha, lossless RGB, dimension limits, invalid JPEGs, provenance manifests, and bounded ZWS LZMA.
- Synthetic timeline tests for nested sprite frames, placements, removals, labels, and malformed transforms.
- Synthetic vector shape tests for solid fills, straight contours, quadratic curves, malformed records and source provenance.
- Synthetic UI asset packaging tests for nested image paths, hashes and path/extension rejection.

This is an evolving native gameplay slice, not full Social Wars parity. The Android host and JNI integration are present in source, but the project has not yet passed an authorised compile, emulator run, or physical-device validation.

## Target architecture

1. **Native simulation (Rust):** world state, construction, resources, unit orders, movement,
   combat, AI, campaign progression, save/load, and deterministic replay.
2. **Asset pipeline (Rust/Python tools):** inventory original assets, inspect SWF/JPEG/audio
   metadata, extract permitted raster/vector/audio content, build texture atlases and animation
   clips, and retain an original-ID-to-native-ID mapping. SWF files are source containers only;
   the new runtime will not execute them.
3. **Native presentation:** Android OpenGL ES 2.0 baseline for ARMv7 compatibility, with an
   optional ES 3 path. A small platform layer owns surfaces, touch, audio output, lifecycle,
   and asset I/O; it is not a game engine.
4. **Game UI:** native menus, HUD, building placement, unit selection, combat feedback, and
   accessibility/scaling.
5. **Compatibility bridge:** import legacy catalogue, village, and save data into explicit native
   schemas. Unknown legacy fields are preserved in migration/export paths rather than discarded.
6. **Online services (later):** account/session, authoritative server validation, matchmaking,
   and anti-cheat. Offline play is the first milestone; online play must not trust client-reported
   combat outcomes.

## Rendering constraints

- OpenGL ES 2.0 is the minimum target so the original 32-bit ARMv7 device remains supported.
- Prefer sprite atlases, batched quads, cached geometry, and bounded texture memory.
- Avoid loading the historical Flash client collection into the APK. The original asset plan
  identifies the 1.5.4 gameplay set separately from historical client builds.
- All asset imports must preserve provenance and IDs; do not silently replace original artwork
  with unrelated placeholder art.

## Milestones

- [x] Native simulation data model and first world operations.
- [x] Building placement validation and resource accounting.
- [x] First deterministic combat primitive and render-scene extraction.
- [x] Isometric camera projection and culled draw-list preparation.
- [x] Initial C ABI bridge for the future Android/JNI renderer.
- [x] Original catalogue and ordered patch import.
- [x] Deterministic A* pathfinding and versioned native saves.
- [x] Initial source asset inventory tool.
- [x] SWF timeline/tag structural inspection and synthetic parser tests.
- [x] Bounded SWF bitmap extraction for FWS/CWS/ZWS, JPEG and lossless formats, with provenance manifests.
- [x] Initial non-executing animation timeline and placement extraction.
- [x] Native validation and character-ID indexing for extracted bitmap manifests.
- [x] Native validation and sprite-ID/frame indexing for extracted animation timelines.
- [x] Deterministic texture-atlas region layout planning for ES2-compatible pages.
- [x] SWF vector-shape extraction for DefineShape/2/3/4 and Android solid/gradient/bitmap fill rasterization.
- [x] Curated 265-source Social Wars runtime sprite package covering the selected original building, defence, factory, hangar, land/air/naval unit and decoration catalogue.
- [x] Bounded original UI image package with SHA-256 provenance and Android loader.
- [x] Source-matched 264-image building/unit thumbnail package for native catalogue palettes.
- [x] Bounded original 140-file MP3 audio package with per-file SHA-256 provenance and Android SoundPool/MediaPlayer wrapper.
- [x] Separate 24-file combat-FX extraction under an fx/ sprite-key prefix, preserving source hashes and character-ID isolation.
- [x] Bounded SWF morph-shape extraction (`DefineMorphShape`/`DefineMorphShape2` start/end geometry), PlaceObject3 filter-list decoding, animation-state timeline slicing, scissor clipping, and expanded audio/FX/UI allow-lists.
- [ ] Complete asset inventory and full 862-SWF catalogue conversion parity (remaining: true per-vertex morph interpolation, embedded font glyphs, broader source registration, and audio mixing parity).
- [x] Initial Android OpenGL ES 2.0 board-preview renderer and pan/pinch camera input.
- [x] Initial original sprite-texture upload, per-source atlas pages, and root/nested timeline playback for a curated building/unit set.
- [x] Initial 265-source catalogue-backed runtime sprite package, with a curated subset loaded into the native scene renderer.
- [ ] Full 862-SWF catalogue coverage, true per-vertex morph interpolation, embedded SWF fonts, and complete audio mixing/parity.
- [x] Initial nested animation timeline playback, per-source bitmap atlases, and basic UI/combat audio playback.
- [ ] Complete animation state parity, full-catalogue atlas streaming, and audio mixing parity.
- [x] Native HUD, searchable building/unit palettes, placement/preview, move/attack/collect/upgrade controls, Research Lab, 12-stage Campaigns, Goals progress tracking, Offline Resume summary, and interface scaling.
- [ ] Complete original menu layout & visual polish parity across all device resolutions.
- [x] Core single-player economy (storage caps, offline settlement, training queues, worker shifts, 14-tech research, goal progress evaluation) and tactical AI (Ground/Air/Naval domains, turret auto-fire, anti-air, campaign battles).
- [x] Original catalogue, ordered compatibility patch import, and extended legacy save import (`completed_research`, `questsRank`, `completedGoals`, 8-tuple items).
- [ ] Full legacy edge-case parity (all expansion/gift/event fields and unmapped legacy items).
- [x] Source-level Android host/JNI integration targeting ARMv7 and ARM64.
- [ ] Compile, unit-test execution, emulator validation, and physical-device performance/compatibility validation.
- [x] 12-stage offline campaign progression implemented in Rust/JNI/Android (pending on-device verification).
- [ ] Online services and server-authoritative battles (out of scope for offline single-player).

## Legacy map-expansion progress

Legacy import reads the selected map's original `expansions` ID array, de-duplicates positive IDs,
and stores the total beyond the four initial plots. Goals 43/53/65/78/89 use the imported
permanent expansion count. This is migration-only progress: native land purchases, adjacent-plot
validation, and source-accurate expansion costs are not implemented yet.

## Multi-unit movement

The native session accepts a verified `order_move_group` command for 2–16 locally owned units.
It assigns distinct nearby destinations around the selected map cell and commits the orders
atomically, so a stale/invalid member cannot leave a partially moved group. Successful commands
increment a serde-defaulted lifetime counter used by Goal 29 and preserved in saves/checksums.

## Local empire identity

The offline world stores a player-chosen empire name and exposes a sequence-checked
`set_empire_name` command for the Android host. Blank names, control characters, and values
longer than 24 Unicode characters are rejected. The name is included in save/restore,
the world checksum, and Goal 31 progress; older saves default to an empty name.

## Original font assets

The preserved repository contains the original Arial Rounded Bold and Komika Axis fonts as two
compressed SWF files under `assets/fonts/`; it does not contain standalone TTF/OTF/WOFF files.
The native text renderer still needs a bounded, non-ActionScript glyph-outline/atlas extraction
path before these fonts can replace the Android system fallback.

## Verifiable single-player goals

Goal rewards are checked against explicit native gameplay metrics rather than broad keyword guesses.
Supported objectives read source catalogue IDs/properties for farms, decorations, wonders, and training facilities,
include real worker assignments to farms, distinguish light archers from armored ranged units, count distinct collected farm buildings, restore historical map-expansion milestones from legacy saves, and use persisted lifetime counters for resource collections, completed player training, harvested trees, group moves, and combat results.
Cow/Sheep inventory objects are not treated as capture proof because they can also be purchased; objectives requiring an actual capture/drop event, ranch-deposit action, absent online/social mechanics, or Gold Mine/Gold Vein objects remain unavailable instead of being granted
for unrelated actions. The lifetime counters are serde-defaulted for older saves and included in
the deterministic world checksum. This keeps resource spending from erasing historical quest
progress and makes collection/combat milestones survive save/restore.

## Simulation transaction boundary

The Android-facing native session commits each simulation tick atomically: all unit movement/combat results, worker-job cleanup, combat events, and the tick counter are accepted together or none are committed. This protects saved world state from a partial update if pathfinding or combat returns an error.

## Important limitation

Original game assets can be reused only where the project has the necessary rights to do so.
The GPL license of the preservation launcher does not automatically relicense the original Social
Wars artwork, music, or other game content. Keep original assets separate from engine source and
record their source and permissions.

### Catalogue-backed collection

Building records retain the original `collect`, `collect_type`, `max_collects`, and `activation` values. Manual collection uses checked resource arithmetic, finite per-building collection limits, collection cooldowns, and the original `collect_xp`. The native session also imports the original 100-level progression table, grants configured experience for supported player actions, and applies each level reward once. Worker shifts use the source `COLLECT_MINUTES` and `COLLECT_MULTIPLIER` settings, persist across saves, and can be claimed after their completion time. Exact storage-cap enforcement and automatic background production remain open.
