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
- An initial Android host in `../native-host/`: landscape Activity, OpenGL ES 2.0 isometric board preview, pan/pinch zoom, and a JNI bridge that uses the Rust camera projection. This is a host/rendering proof of integration; it does not yet decode original textures or play SWF-derived animation clips.
- Native Rust manifest loaders that validate bitmap IDs, dimensions, provenance hashes, alpha references, safe relative paths, sprite IDs, frame sequences, and placement/removal event structure before the renderer consumes them.
- A deterministic, padding-aware multi-page texture-atlas layout planner with power-of-two page sizing and per-character source/alpha metadata. Its JSON layout is exposed through the C ABI with a size-query/output-buffer contract. The C ABI also exposes bitmap and animation-manifest validation entry points. Pixel decoding and GPU uploads remain the Android host's responsibility.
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

This is a domain/simulation layer, not yet a playable renderer or Android application. A small C ABI exposes the protocol version and validated isometric camera projection for a future JNI/OpenGL ES host.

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
- [x] Curated 69-source Social Wars runtime sprite package covering resource buildings, defences, factories, hangars, land/air/naval units and tree decorations.
- [x] Bounded original UI image package with SHA-256 provenance and Android loader.
- [x] Source-matched 69-image building/unit thumbnail package for native catalogue palettes.
- [x] Bounded original 21-file MP3 audio package with per-file SHA-256 provenance and Android SoundPool/MediaPlayer wrapper.
- [x] Separate 24-file combat-FX extraction under an fx/ sprite-key prefix, preserving source hashes and character-ID isolation.
- [ ] Complete asset inventory and SWF-to-native asset conversion pipeline (remaining: bitmap-filled vector rendering, morph shapes, JPEG table repair, full clip/filter semantics, fonts/audio and broader atlas packing).
- [x] Initial Android OpenGL ES 2.0 board-preview renderer and pan/pinch camera input.
- [x] Initial original sprite-texture upload, per-source atlas pages, and root/nested timeline playback for a curated building/unit set.
- [x] Initial 69-source catalogue-backed runtime sprite loading, world-scene placement and ordered bitmap/vector draws.
- [ ] Full 862-SWF catalogue coverage, exact animation-state parity, advanced filters/morphs, fonts and audio.
- [ ] Animation timeline, sprite atlas, and audio mixer.
- [ ] Native HUD and base editing interface.
- [ ] Complete construction/economy/unit/combat rules.
- [ ] Legacy save/catalogue importer.
- [ ] Android ARMv7/ARM64 host integration.
- [ ] Offline campaign parity and device validation.
- [ ] Online services and server-authoritative battles.

## Important limitation

Original game assets can be reused only where the project has the necessary rights to do so.
The GPL license of the preservation launcher does not automatically relicense the original Social
Wars artwork, music, or other game content. Keep original assets separate from engine source and
record their source and permissions.

### Catalogue-backed collection

Building records now retain the original `collect`, `collect_type`, and `max_collects` values. The session can collect from an existing building, add the correct resource with checked arithmetic, enforce finite per-instance collection counts, and report the reward via C ABI. A zero maximum is treated as unlimited. Per-building collection counts are serialized with a backwards-compatible default for saves created before this field existed. The original `activation` value is enforced from building placement and between later manual collections; `collect_xp` is added to the saved world experience balance. Automatic background production, storage capacities, and level progression remain future work.
