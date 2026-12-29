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

The independent Rust engine under `android/native-engine/` imports the original base catalogue and
all five preservation patches (470 buildings and 429 units). It supports validated building
placement, resource accounting, unit spawning with resource costs, deterministic A* movement
around building footprints, direct move orders with destination reservation, explicit unit attack
orders, footprint-aware attack range, and deterministic attack resolution during simulation ticks.
Building placement and unit spawning reject occupied cells; pathfinding respects other units and
reserved movement destinations. Save validation checks unit occupancy and movement targets, while
older saves remain readable through a default for the new movement field. Renderer-neutral scene
items now carry `idle`, `move`, or `attack` intent states. Versioned native world save/load and
renderer-neutral scene extraction are implemented. These are engine-level systems; the Android
screen does not yet expose the full building, training, or attack command interface.

The SWF asset pipeline now inspects FWS/CWS/ZWS files without executing ActionScript, extracts
JPEG2/JPEG3/JPEG4 and lossless bitmap payloads, preserves grayscale alpha planes, and exports
root/nested timeline placement events. A bounded batch extractor creates collision-free per-file
namespaces and records source hashes plus manifest paths. Its include-list mode selects a small
curated set and rejects unsafe paths.

The Android GLES2 host now decodes extracted bitmaps, builds bounded atlas pages, uploads textures,
validates that bitmap and timeline manifests share the same source SHA-256, and plays per-file root
and nested sprite timelines. The initial curated preview includes the original house, command
center, workshop, Red Tank, soldier, and Avenger Mech assets. Each SWF keeps its own character-ID
namespace and animation clock. The six sprites are still shown at illustrative preview positions;
the renderer is not yet driven by the Rust world scene, and timeline behavior is not yet proven
pixel-identical to Flash.

The CI workflow now compiles the native host for ARMv7 and ARM64 without packaging an APK. The
legacy offline APK workflow has been gated behind a manual dispatch input that defaults to false;
push-triggered validation skips APK packaging. The native-engine validation is green for the current occupancy/save rules. A prior Android host
compile passed after the sparse-checkout fix and confirmed extraction of all six curated SWFs
(251 bitmap records and 240 nested sprites), followed by successful Kotlin/native compilation for
both ABIs. The later timeline-clock and ordered sprite-batching changes are being recompiled by CI.

This is not yet a playable native game. Full catalogue-driven rendering, Android gameplay controls,
legacy save migration, audio, vector-shape conversion, and physical-device validation remain open.
The original Ruffle path remains intact as a fallback.

## Work streams

### A. Asset conversion
The SWF scanner, embedded bitmap extractor, timeline extractor, bounded batch pipeline, namespaced
manifests, GLES2 atlas upload, and initial timeline playback are in place. Next expand the curated
set by catalogue category, add source-to-native catalogue binding, repair JPEG table edge cases,
convert vector shapes, and handle fonts/audio. Preserve exact source paths, hashes, and original IDs;
never merge character IDs across SWFs.

### B. Simulation
Deterministic construction/resource checks, unit spawning costs, pathfinding, attack orders, and
tick-based movement/combat primitives are implemented in Rust. Next add player-controlled movement
orders, production/storage/research queues, construction timers/upgrades, target/AI rules, rewards,
campaign progression, and a stable Android session bridge. The server must be authoritative for
any future online battles.

### C. Rendering and interaction
The Android GLES2 host, camera projection, pan/zoom, per-source texture atlases, and initial SWF
timeline playback are implemented. Next connect the renderer to Rust world scene packets, add
depth-aware sprite batching, proper sprite registration/hit boxes, selection/placement gestures,
combat effects, HUD, and scalable native menus. No game-engine framework is introduced.

### D. Persistence and compatibility
Define versioned native save schemas. Import legacy profile/map/catalogue data without losing
unknown values. Keep migration reversible where practical.

### E. Android delivery
The ARMv7/ARM64 native host compile workflow is in place; APK packaging is opt-in and remains
disabled on pushes. Next add lifecycle-safe storage/audio/input and a bounded asset delivery format.
Only package the reviewed curated runtime set while the full catalogue conversion remains in progress.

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
