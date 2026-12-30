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

The independent Rust engine imports the original 1.5.4 catalogue and all five preservation
patches (470 buildings and 429 units). It supports validated construction, resource spending,
training costs, deterministic A* movement, reserved move destinations, attack orders, range-aware
combat, simulation ticks, and versioned save/load. Scene snapshots carry source sprite keys,
world positions, footprints, and idle/move/attack intent. The native session is exposed through a
C ABI and JNI wrapper to Android.

The source collection contains 862 SWF sprite files (about 357 MiB), hundreds of UI/background
images, and additional audio/font resources. The build intentionally does not package the entire
historical collection. Instead, a selected 30-source SWF set is extracted into separate
source-hash namespaces. The selection spans original resource factories, houses, command centre,
market, hospital, academy, hangars, turrets, bunker, nuclear plant, allied building, workers,
soldiers, tanks, bazooka units, APC, aircraft, helicopter, ship, general, and Avenger Mech.
Each source has its own bitmap, timeline, and vector-shape manifests; character IDs are never
merged between SWF files.

The SWF tools inspect FWS/CWS/ZWS without executing ActionScript. They extract JPEG2/JPEG3/JPEG4
and lossless bitmaps with alpha provenance, root and nested timelines, and DefineShape/2/3/4
geometry including solid/gradient/bitmap-fill descriptors and quadratic curves. The Android host
rasterizes the supported solid and gradient vector fills into bounded GPU textures and draws
them in timeline order when no bitmap atlas region exists. Unsupported shape records and fills
remain explicitly recorded; bitmap-filled vectors, morph shapes, full clip/filter semantics, and
pixel-identical Flash rendering are still open.

The Android GLES2 host now loads the selected original SWFs and a curated package of 42 original
English UI/campaign images. It validates source hashes, builds per-file bitmap atlases, advances
nested SWF timelines independently, batches contiguous bitmap quads, and renders supported vector
shapes in the original display-list order. Memory ceilings bound atlas pixels, vector pixels, and
vector texture count for ARMv7. The sprite package is still intentionally a curated subset rather
than all 862 source files.

The native Android scene is now 16x16 and populated from original catalogue entries: resource
factories, market, hospital, command centre, garage, academy, hangars, defences, nuclear plant,
allied building, and multiple land/air/naval units. The HUD uses selected original resource artwork
for gold, cash, wood, oil, and steel. The control bar uses original recruitment/building UI art and
offers scrollable catalogue-driven unit-training and building-placement palettes, move, attack,
cancel, save, and restore actions.
Touch coordinates are converted to grid cells and building hit testing respects footprints.
World state is restored at startup and saved when Android backgrounds the app.

This remains an evolving native gameplay slice, not yet a full Social Wars parity build. The current
focus is expanding the original asset categories and filling rendering gaps. Production/economy
timers, upgrades/research, full UI/navigation and campaign screens, richer AI, audio playback,
bitmap-filled vector shapes, morph animations, exact sprite registration/depth, and target-device
visual verification remain open. Ruffle remains available as a fallback.

## Work streams

### A. Asset conversion
The SWF scanner, bitmap/timeline/vector-shape extractors, bounded batch pipeline, namespaced
provenance manifests, GLES2 atlases, nested timeline playback, and supported vector-fill rasterization
are in place. The selected 30-source catalogue set and curated original UI image pack are integrated.
Next add bitmap-filled vector rendering, morph-shape support, more catalogue categories, fonts/audio,
and improved SWF filter/clip semantics. Preserve paths, hashes, and IDs; never merge character IDs.

### B. Simulation
Construction/resource checks, training costs, pathfinding, manual move orders, attack orders,
footprint/range checks, and deterministic tick-based combat are implemented in Rust. A persistent
session now connects the catalogue and world state to Android through JNI. Next add production and
storage queues, construction timers/upgrades, research, target/AI rules, rewards, campaign
progression, and later authoritative server support for online battles.

### C. Rendering and interaction
The Android GLES2 host now renders a larger 16x16 catalogue-backed world, per-source bitmap atlases,
nested SWF timelines, supported vector-shape textures, and selected original UI/resource art. It
includes ordered sprite batching, building-footprint hit testing, construction/training/move/attack
controls, a resource HUD, and persistence. Next refine sprite registration/depth, exact animation
state mapping, original campaign/base menus, selection/placement previews, combat effects, and
scalable native screens. No game-engine framework is introduced.

### D. Persistence and compatibility
Define versioned native save schemas. Import legacy profile/map/catalogue data without losing
unknown values. Keep migration reversible where practical.

### E. Android delivery
The ARMv7/ARM64 native host compile workflow is in place; APK packaging is opt-in and remains
disabled on pushes. The host stores/recovers native saves in app-private storage. A bounded task
packages selected original UI images separately from the selected SWF runtime set. Next add legacy
profile/save migration, native audio playback, asset-pack versioning/updates, and device validation.
Only package reviewed subsets while the full original collection remains larger than the practical
APK memory/package budget.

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
