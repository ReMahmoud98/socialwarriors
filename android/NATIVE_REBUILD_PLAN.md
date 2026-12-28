# Native Social Wars Rebuild Plan

## Product direction

Build the second-generation Social Wars as a native game with improved controls, stability,
performance, usability, and maintainable systems, while preserving the original game's identity,
content IDs, visual language, and recognizable animations wherever the available assets permit.

## Non-negotiable constraints

- Work directly on `main`; do not create branches.
- Do not remove the existing Ruffle preservation path until native parity is proven.
- The native runtime must not execute SWF/AVM bytecode or embed another game engine.
- Keep ARMv7 (32-bit) as a supported baseline, as well as ARM64.
- Separate source code, original asset payloads, and generated native asset packs.
- Never claim a feature is complete until it is implemented and validated on target hardware.

## Migration strategy

Use the existing Social Wars 1.5.4 data as the specification, not as the runtime:
catalogue IDs, building dimensions, costs, unit statistics, village layouts, progression data,
sprite identities, and sound references should be imported into typed native definitions.

Implement native gameplay incrementally. The legacy player remains available as a comparison
reference during development, but the eventual native APK must be able to launch and play without
Ruffle or a Flash runtime.

## Current implementation status

The first independent Rust foundation is committed under `android/native-engine/`. It currently
imports the original base catalogue plus all five preservation patches (470 buildings and 429
units), validates placement and resources, resolves a deterministic building attack, finds
grid paths around building footprints, emits renderer-neutral scene items, and reads/writes a
versioned native world save. The source asset inventory tool records SWF headers and SHA-256
hashes. A separate non-executing SWF inspector now indexes FWS/CWS/ZWS structure, nested
sprite timelines, and visual/audio/font tag families; synthetic fixtures protect its parser.
The Rust simulation suite now passes 30 tests, including isometric camera projection,
pan/zoom, viewport culling, draw ordering, and sprite metadata validation. Twenty-three synthetic Python tests cover SWF parsing, JPEG/lossless/ZWS bitmap extraction, and nested animation timelines. The native library also exposes a small C ABI for
protocol-version negotiation and validated isometric camera projection, with null-pointer and
invalid-input handling covered by Rust tests. CI also extracted one embedded bitmap from the real
original building asset `assets/sprites/0001_house_1_m.swf`, confirming the pipeline works beyond
synthetic fixtures.

This is not yet a playable native game: original SWF artwork has not yet been converted into
native texture atlases/animation clips, and there is no Android OpenGL ES host connected to the
simulation.

## Work streams

### A. Asset conversion
Inventory all required 1.5.4 assets; identify SWF vector shapes, timelines, embedded bitmaps,
audio, fonts, and dependencies. The first structural scanner now indexes SWF tags and nested
sprite timelines without executing scripts. Isometric camera projection and renderer-neutral
draw-list preparation are also in place. Next implement safe extraction of embedded raster assets
and vector-shape rendering data, then convert supported visual content into texture atlases and
animation metadata. Keep exact source paths, hashes, and original IDs. Flag assets that require
manual reconstruction.

### B. Simulation
Build deterministic systems for construction, resource production, storage, research, training,
unit movement, target selection, combat, damage, destruction, rewards, campaign and AI opponents.
The server must be authoritative for any future online battles.

### C. Rendering and interaction
The first C ABI bridge and header are now in place for a future JNI host. Implement a small OpenGL ES 2 renderer with an isometric camera, sprite batching, depth ordering,
touch hit testing, camera pan/zoom, effects, and UI scaling. No game-engine framework is introduced.

### D. Persistence and compatibility
Define versioned native save schemas. Import legacy profile/map/catalogue data without losing
unknown values. Keep migration reversible where practical.

### E. Android delivery
Build a minimal native Android shell with lifecycle-safe rendering/audio/input and ARMv7/ARM64
packaging. Asset data should be installed or downloaded in verified chunks rather than blindly
inflated into APK assets.

## Acceptance gates

1. The native demo renders a real imported Social Wars scene, not only test shapes.
2. The player can select, place, move, and upgrade buildings.
3. Resource accounting, unit training, movement, and combat are deterministic and saved.
4. Campaign/NPC maps can be played without network access.
5. The same save can be reopened after process death and app restart.
6. ARMv7 and ARM64 builds run on physical devices with stable frame pacing and bounded memory.
7. Ruffle can be removed only after feature and asset parity is demonstrated.


## Bitmap extraction milestone

The native asset pipeline now includes `android/native-engine/tools/swf_extract_bitmaps.py`.
It extracts JPEG2/JPEG3/JPEG4 image payloads and SWF lossless bitmap formats 3, 4, and 5,
writes lossless pixels as PNG, converts validated JPEG alpha planes to grayscale PNG, and
writes a manifest containing character IDs, dimensions, source names, and SHA-256 provenance.
The extractor supports FWS/CWS/ZWS, including bounded raw-LZMA decompression with a capped dictionary size. A real building SWF has passed through the extractor. JPEG dimensions are parsed from frame headers, not guessed.
The output retains JPEG and alpha as separate assets; compositing and JPEG table repair remain
follow-up work. The extractor never executes ActionScript.


## Animation timeline extraction milestone

Added `android/native-engine/tools/swf_timeline.py` to index root and nested DefineSprite
timelines without executing ActionScript. The first version records frame boundaries, frame labels,
PlaceObject2 character IDs/depths/matrices/color transforms, and RemoveObject2 events. It preserves
twip-based translation values and fixed-point scale/skew values in JSON. PlaceObject3, clip-action
execution, and advanced filter payloads remain outside this first pass. Synthetic tests cover nested
sprite placement, removal events, labels, and malformed matrix data.


The timeline indexer now also reads PlaceObject3 class names, character IDs, transforms,
blend/cache/visibility metadata where the optional layout is directly parseable, and records
filter-list tails as opaque byte lengths rather than interpreting executable content. Clip-action
payloads remain intentionally unexecuted.


The Rust core now includes `assets.rs` and `timeline.rs`: validated import/indexing for bitmap
manifests and animation timeline manifests. These validate source hashes, safe relative asset paths,
unique character/sprite IDs, image dimensions, frame ordering, and typed placement/removal event
structure before the renderer uses imported data.


The renderer preparation layer now includes `atlas.rs`, a deterministic shelf-based multi-page
atlas layout planner. It groups extracted bitmap dimensions into power-of-two pages within a
configurable ES2 texture limit, reserves sampling padding, and retains character IDs, source paths,
formats, and separate alpha references. This is a layout plan only; Android still needs to decode
source pixels, composite JPEG alpha, upload textures, and issue draw calls.


The C ABI now exposes `sw_native_atlas_layout_json`: Android can pass the extracted bitmap
manifest, query the required output buffer size, and receive a deterministic JSON atlas layout.
The function validates manifest data and returns explicit status codes; actual bitmap decoding,
JPEG-alpha compositing, texture creation, and OpenGL ES draw calls are still pending in the
Android platform host.


The C ABI now also exposes validation entry points for bitmap and animation timeline manifests.
The Android host can validate JSON and provenance before consuming any extracted file references,
then request a deterministic atlas layout through the same native library.
