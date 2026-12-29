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
placement, resource spending, unit spawning, deterministic A* movement around building footprints,
direct move orders with reserved destinations, explicit attack orders, range-aware combat, and
simulation ticks. Building/unit overlap is rejected, and save validation checks occupied cells and
movement targets. Renderer-neutral scene snapshots include sprite keys, world coordinates,
footprint dimensions, and idle/move/attack intent. Versioned world save/load remains compatible
with older saves that do not contain a movement target.

A persistent `NativeSession` now owns one world and the preserved catalogue. Its C ABI supports
session creation/restoration/destruction, building placement, unit spawning, movement/attack
orders, ticking, and two-phase JSON save/snapshot output. JNI exposes these functions to Kotlin,
and `NativeGameSession` is a synchronized, closeable wrapper around the native handle. Automatic
Rust validation covers session creation, movement orders, scene snapshots, save/restore, and the
C ABI round trip.

The SWF asset pipeline inspects FWS/CWS/ZWS without executing ActionScript, extracts JPEG2/JPEG3/JPEG4
and lossless bitmap payloads, preserves grayscale alpha planes, and exports root/nested timeline
placement events. The bounded batch extractor uses collision-free per-file namespaces, source
hashes, explicit safe include lists, staging directories, and aggregate output limits.

The Android GLES2 host loads six curated original sources: House, Command Center, Workshop,
Red Tank, Soldier, and Avenger Mech. Their 251 bitmap records and 240 nested sprites are packaged
in independent namespaces. Each bitmap/timeline pair must share the source SHA-256. Atlas memory
is bounded, alpha expansion is scanline-based for ARMv7, nested timelines have independent clocks,
and contiguous timeline sprites are batched without changing display-list order.

The Android screen now restores a valid app-private save at startup and saves the native session when
Android backgrounds the Activity. It creates a native village from the preserved catalogue, renders entities from
the Rust scene snapshot rather than fixed preview anchors, and provides basic House placement,
Soldier training, move, attack, save, and restore controls, plus a live resource HUD. Resource
balances come from native world snapshots. Touch coordinates are converted back to isometric grid
cells; building placement uses the engine's collision/resource checks and attack selection uses
building footprints. The simulation advances on a bounded renderer tick. This is an
initial native gameplay slice, not a finished game: construction placement UI, production queues,
economy timing, research, campaign/AI, effects, full animation-state mapping, and physical-device
validation remain open. Visual placement and animation parity must still be checked on target
hardware before calling this playable or complete.

The Android CI workflow compiles Kotlin and native libraries for ARMv7 and ARM64 without creating
an APK. The legacy offline APK workflow requires a manual dispatch input that defaults to false.
The original Ruffle preservation path remains intact as fallback.

## Work streams

### A. Asset conversion
The SWF scanner, embedded bitmap extractor, timeline extractor, bounded batch pipeline, namespaced
manifests, GLES2 atlas upload, and initial timeline playback are in place. Next expand the curated
set by catalogue category, add source-to-native catalogue binding, repair JPEG table edge cases,
convert vector shapes, and handle fonts/audio. Preserve exact source paths, hashes, and original IDs;
never merge character IDs across SWFs.

### B. Simulation
Construction/resource checks, training costs, pathfinding, manual move orders, attack orders,
footprint/range checks, and deterministic tick-based combat are implemented in Rust. A persistent
session now connects the catalogue and world state to Android through JNI. Next add production and
storage queues, construction timers/upgrades, research, target/AI rules, rewards, campaign
progression, and later authoritative server support for online battles.

### C. Rendering and interaction
The Android GLES2 host now renders catalogue-backed Rust scene snapshots, with pan/zoom, per-source
atlas pages, nested SWF timelines, ordered sprite batching, building-footprint hit testing, and
basic building placement/move/attack/training controls. Next refine sprite registration/depth,
support full animation-state mapping, broader building selection and placement preview, combat
effects, HUD/resource panels, and scalable native menus. No game-engine framework is introduced.

### D. Persistence and compatibility
Define versioned native save schemas. Import legacy profile/map/catalogue data without losing
unknown values. Keep migration reversible where practical.

### E. Android delivery
The ARMv7/ARM64 native host compile workflow is in place; APK packaging is opt-in and remains
disabled on pushes. The host now owns and closes native sessions with the Activity lifecycle and
stores manual saves in app-private storage. Next add migration of original save/profile data,
audio, process-death recovery, and a bounded asset delivery format. Only package the reviewed
curated runtime set while the full catalogue conversion remains in progress.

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
