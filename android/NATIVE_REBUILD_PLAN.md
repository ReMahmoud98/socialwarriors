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

The independent Rust engine imports the original 1.5.4 catalogue and all five preservation patches
(470 buildings and 429 units). It supports validated construction, resource spending, training
costs, deterministic A* movement, reserved move destinations, attack orders, range-aware combat,
simulation ticks, and versioned save/load. Scene snapshots carry source sprite keys, world
positions, footprints, and idle/move/attack intent. A persistent native session is exposed through
C ABI and JNI to Android.

The native catalogue imports the original economy storage metadata and worker-production schedule as typed configuration. Runtime storage-cap calculation remains gated on verifying the exact source formula rather than guessing from silo fields. The original collection contains 862 SWF sprite files (about 357 MiB), hundreds of UI/background
images, and audio/font resources. The build intentionally avoids copying this entire collection
into the app. Instead, 265 selected original SWFs are extracted into independent source-hash
namespaces. The selection covers the original houses, command centre, resource factories/fields,
market, hospital, academy, hangars, turrets, bunker, nuclear plant, allied/Stoneage structures,
rocket launcher, chained assets, trees, general, workers, soldiers, tanks, jeeps, bazooka, APC,
aircraft, helicopter, ship, Avenger Mech, and Reptile Gun. Each SWF has its own bitmap, timeline,
and vector-shape manifests; character IDs are never merged across sources.

The SWF tools inspect FWS/CWS/ZWS without executing ActionScript. They extract JPEG2/JPEG3/JPEG4
and lossless bitmaps with alpha provenance, root/nested timelines, and DefineShape/2/3/4 geometry
including solid, gradient and bitmap-fill descriptors plus quadratic curves. Android rasterizes
supported vector fills (including atlas-backed bitmap fills) to bounded textures and draws them in
timeline order where no bitmap-region record exists. Morph start/end rasters now cross-fade at the
actual PlaceObject ratio with interpolated bounds, avoiding the previous midpoint snap. True
per-vertex morph interpolation, remaining unsupported shape records, advanced filter parity, and
exact Flash pixel parity remain open.

The Android GLES2 host loads the expanded 265-source sprite pack, 24 original combat-FX SWFs, 42
original English UI/campaign images, 264 exact source-matched building/unit thumbnails, and all 140
original MP3 UI/unit/combat/music sounds (about 5.8 MB before packaging metadata). Audio assets are
SHA-256 checked; common effects preload while the remaining unit voices/effects load on demand.
It validates source hashes, builds per-source bitmap atlases, advances nested SWF timelines
independently, batches contiguous bitmap quads, renders supported vector shapes in display-list
order, and plays weapon-specific original bullet, rocket, laser, smoke, water and explosion timelines at Rust combat-event positions and dispatches
matching original MP3 hit sounds. Optional background and battle music can be switched from the UI. Memory ceilings bound atlas pixels, vector pixels, vector texture count, and bitmap-fill
copies for ARMv7. This is still a curated subset rather than all 862 SWFs; the expanded pack covers the entire original build-store building list and the trainable-unit definitions referenced by those store buildings.

The Android host now includes a persistent interface-scale setting (80–140%) that rebuilds the control palette with the selected touch-target scale, plus separate sound-effects mute and persisted background/battle music mode preferences. Successful player actions (construction, training, building upgrades, worker assignment, collection, relocation, and issued unit orders) schedule a debounced local save; Android backgrounding still performs an immediate atomic save. These are source-level integrations and remain pending Android device validation.

The native Android world is now 20x20. Its starter village uses original catalogue entries for
resource factories and fields, market, hospital, command centre, garage, academy, hangars,
defences, nuclear/allied/Stoneage structures, grape/corn fields, rocket launcher, field hospital,
Skylander/Reptile academies, chained assets and apple/pear trees. Land, air and naval catalogue
units are represented, including the Reptile Gun. The HUD uses original resource-pack icons for
gold, cash, wood, oil and steel. Scrollable catalogue palettes expose original unit training and
building placement, plus move/attack/cancel/save/restore controls. The native session restores at
startup and saves when Android backgrounds the Activity.

Starter layout coordinates were checked for building overlap, unit/building collisions, unit
stacking and map bounds; starter resource balances were checked against the selected catalogue
costs. These checks are code/data checks, not physical-device gameplay validation.

Combat events include the target footprint and world location so the renderer can place original
FX after a target is destroyed. The FX package uses a separate fx/ character-ID namespace and
independent memory ceilings from the building/unit atlases.

The native Android controls also expose building/production monitoring, level-aware building catalogue filtering, population-capacity indicators and training guards, searchable inventory and upgrade lists, upgrade confirmation, and worker production status refresh. Ready resource collections can activate the collection command directly from the status monitor. These convenience layers do not replace native-engine validation and are still pending on-device interaction checks.

This remains an evolving native gameplay slice, not yet full Social Wars parity. The native
session imports the original 100-entry level table, persists the player's level, advances levels from
cumulative experience, grants the matching source-catalogue resource reward once, and exposes
level/next-threshold data to the Android HUD. Original `xp` rewards are imported for buildings and
units; successful native placement, training, and resource collection award their configured XP and
apply level rewards atomically. Original per-building `trains_ids` mappings and building/unit `min_level` requirements are
imported. The native snapshot exposes level-unlocked buildings and the deduplicated unit list
trainable by currently placed, level-eligible facilities. Android build selection rejects locked
buildings and training rejects units without an eligible facility; starter-village seeding remains
compatible. Legacy saves without a level derive it from existing experience without replaying
historical rewards. Player-placed buildings now use original `build_time` durations; their
start/completion timestamps and one-time pending construction XP are saved with backwards-
compatible defaults. Completed timers are finalized atomically on world snapshots, collection, or
training; collecting from an unfinished building and training from an unfinished facility are
rejected. The GLES2 scene draws an individual progress bar for each unfinished building and the HUD
shows the active count and nearest completion time. Starter-village seed buildings and units use
separate no-XP, instant setup paths, so populating the starting scene does not grant free player
rewards. Worker shift assignment, persisted production jobs, reward claiming, checked inventory
grant/consumption, and executable source-linked building upgrades are now implemented across Rust,
C ABI, JNI and Android controls. Remaining economy work includes verifying worker-yield rounding,
automatic production/idle progression, exact storage caps and silo rules, plus connecting inventory
rewards to quests, campaigns, collections and store flows. Research Lab and a 12-stage campaign are implemented in the native slice; source-parity/balance review,
complete original mission/quest content, richer AI, remaining morph/filter/font support, exact sprite
registration/depth and target-device visual verification remain open. Original `upgrades_to` links are imported and validated against
the catalogue; completed buildings now execute the linked upgrade after target-level, resource,
inventory, footprint, collision and worker-assignment checks. Upgrade instance IDs and placement
are preserved, and target build timers and XP rewards are applied. The full original 140-file MP3 library is packaged under the existing 8 MiB aggregate ceiling;
common effects preload and all remaining sounds are available through on-demand loading. Sound
mixing, richer action-specific voice routing, and target-device verification remain open. Ruffle
remains available as a fallback.

## Work streams

### A. Asset conversion
The SWF scanner, bitmap/timeline/vector-shape extractors, bounded batch pipeline, namespaced
provenance manifests, GLES2 atlases, nested timeline playback, and supported vector-fill rasterization
are in place. The expanded 265-source catalogue set and curated 42-image original UI/campaign pack are integrated.
Initial bitmap-filled vector rendering is in place. Next add morph-shape support, more catalogue categories, fonts/audio,
and improved SWF filter/clip semantics. Preserve paths, hashes, and IDs; never merge character IDs.

### B. Simulation
Construction/resource checks, source-mapped training availability, source-level unlock
metadata, training costs and XP, player build-level checks, and a guarded Rust/JNI training command
that validates the unit level and a currently placed eligible facility, plus pathfinding, manual
move orders, attack orders, footprint/range checks, deterministic tick-based combat, and
source-catalogue level progression and level-up rewards are implemented in Rust. Starter-village
seeding retains a separate setup path so existing initial content is not blocked by player unlock
rules. A persistent session connects the catalogue and world state to Android through JNI. Source-timed player construction and completion XP, worker shift assignment/claiming, checked
inventory grant/consumption and persistent ownership, source-linked building upgrades with timers,
and source-driven Android build/training catalogues are implemented. Remaining economy work includes
worker-yield rounding parity, automatic production/idle progression, exact storage caps/silo rules,
training queues, research, full campaign/reward progression, richer AI and later
authoritative server support for online battles.

### C. Rendering and interaction
The Android GLES2 host now renders a 20x20 catalogue-backed world, per-source bitmap atlases,
nested SWF timelines, supported solid/gradient/bitmap-filled vector shapes, 24 original combat-FX
timelines, matched sprite thumbnails, and selected original UI/resource art. It
includes ordered sprite batching, building-footprint hit testing, construction/training/move/attack
controls, a resource HUD, and persistence. Next refine sprite registration/depth, exact animation
state mapping, original campaign/base menus, selection/placement previews, combat effects, and
scalable native screens. No game-engine framework is introduced.

The Android Activity is locked to landscape in the manifest. Mobile input now uses the platform touch-slop threshold to distinguish taps from drags, supports single-finger map panning, and combines two-finger panning with pinch zoom anchored beneath the pinch focus. The command strip is horizontally scrollable so each action keeps a usable minimum touch target on narrow phone screens. These interaction changes are source-reviewed only; physical-device ergonomics and visual parity still require device validation.

The legacy Python command handler and offline compatibility core confirm that moving a map item changes only its coordinates while preserving its identity and stored state. The native path now exposes building relocation through Rust/C ABI/JNI/Android; it retains construction and collection timestamps, costs, worker assignments and instance IDs while rejecting off-map or occupied destinations. The phone UI uses a two-tap flow (select building, then destination). This is a source-matched local behavior, not a claim of complete legacy-server parity.

### D. Persistence and compatibility
Define versioned native save schemas. Import legacy profile/map/catalogue data without losing
unknown values. Keep migration reversible where practical. The level, collection, construction timestamps, completion flags, worker-production jobs, and
native inventory quantities are persisted with backwards-compatible defaults. Building upgrades
commit against the existing building instance and persist the target definition, placement, costs,
required item consumption and construction timer. Importing inventory from older legacy profile/map
saves and full legacy profile migration remain open.

### E. Android delivery
The ARMv7/ARM64 native host compile workflow is in place; APK packaging is opt-in and remains
disabled on pushes. The host stores/recovers native saves in app-private storage. Bounded tasks package the curated original UI images, matching thumbnails, runtime SWF catalog,
FX and audio assets separately. Next add full legacy profile/map migration, asset-pack
versioning/updates, broader sound coverage and device validation.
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

### Resource collection milestone

The native engine now reads the source catalogue's `collect`, `collect_type`, and `max_collects` attributes. Manual collection from a placed building uses checked resource arithmetic, validates the building instance/definition, enforces finite per-building counts, and persists usage counters without invalidating older saves. The Android host has a tap-to-collect command and routes results through Rust C ABI/JNI. Collection respects the original `activation` interval from placement and between collections, and awards the original `collect_xp` value. A building cannot be collected before its separate source `build_time` has completed; construction completion and pending XP survive saves. The timestamp, count and world experience are persisted with backwards-compatible defaults. The original 100-level table is now imported; cumulative experience advances the saved level and grants the corresponding original resource reward once, and the HUD shows the level and experience remaining to the next threshold. Automatic production accumulation and source-accurate storage capacity enforcement remain pending. The native catalogue now imports the original base resource limits, `LIMIT_PER_LEVEL_SILO`, raw `DEPOT_LIMITS` mappings, and each building's silo/depot flags and population value. The actual storage-capacity formula and the meaning of every depot mapping still require source-path verification before enforcing caps; no guessed capacity rule has been added.

### Collection readiness snapshot

The native session snapshot now includes per-building collection readiness, resource kind,
amount, remaining cooldown and finite collection count. The Android world status displays
the number of ready buildings. This is a read-only view of the existing manual collection
rules, not automatic production or a storage-cap implementation. Device validation remains pending.

### Worker-production metadata milestone

The first worker milestone imported source worker/harvester flags, the four source schedules,
and roster visibility. This has since been extended: eligible workers can now be assigned to
completed resource producers, shift timestamps and rewards persist, completed jobs can be claimed,
and workers are released on claim or stale-job cleanup. Fixed-point yields currently round down;
exact source rounding and background/idle accumulation remain pending. Source storage metadata is
still exposed without enforcing an unverified silo-capacity formula.

### Native definition consistency repair

The building definition now contains the population, unit-capacity, silo, and depot fields that
were already parsed by the catalogue and consumed by session snapshots. This restores consistency
between the source parser and the native type. No tests or APK packaging were run for this change.

### Worker production milestone

The native catalogue imports the original worker/harvester flags, each resource producer's worker
capacity, and the four original shift choices (5 minutes, 1 hour, 4 hours, 8 hours) with their
configured multipliers. Native sessions now assign eligible owned workers to completed resource
factories and worker-operated fields, enforce each producer's worker-slot capacity, persist each
shift's start/completion timestamps and reward, expose live/ready job state in snapshots, and
allow a completed shift to be claimed. Claiming credits the configured resource and releases the
worker. Assigned workers cannot receive conflicting move/attack orders; stale jobs are discarded
if their worker or target building no longer exists. Android exposes duration selection, map-based
producer selection, claiming, and available/busy/ready counts in the HUD.

The current integer reward calculation uses fixed-point multipliers and rounds down to whole
resource units. This rounding behavior still needs comparison against the original runtime before
claiming exact parity. The source silo-capacity formula is still not sufficiently established, so
resource-cap enforcement remains open; no guessed silo formula has been shipped. Automated device
validation, construction/production rendering polish, and broader economy parity remain pending.

### SWF morph-shape visibility milestone

The SWF shape extractor now recognizes DefineMorphShape and DefineMorphShape2 tag records and reports them explicitly in the unsupported-record manifest, including character ID and nesting depth. Previously these records were skipped entirely by the shape pass, making the remaining morph gap less visible to asset audits. This is diagnostic coverage only; paired start/end geometry decoding, interpolation, and GLES2 rendering remain open.

### Worker schedule import consistency guard

The production catalogue parser now also rejects duplicate shift durations. This avoids ambiguous UI selection and save-state schedule matching if future source data contains repeated duration entries. The preserved four-entry schedule remains unchanged. No training duration was invented: all 308 source unit records currently carry a zero `training_time` value, so a timed training queue still needs authoritative timing semantics from the original runtime or a preserved server/client contract.

### Offline construction settlement

Restoring a native save now settles construction timers that have elapsed while the game was closed. It reuses the existing atomic completion path, clears the pending construction reward flag, and grants the catalogue XP exactly once as part of the restored session state. This does not add automatic resource generation: building collections remain governed by their source cooldown and finite-collection rules, and completed worker shifts remain explicitly claimable.

### Storage catalogue validation milestone

The native catalogue importer now validates storage configuration as a complete set when any storage setting is supplied: base limits must be non-negative integers, the silo-per-level factor must be finite and within its supported numeric range, and depot mappings must contain the four known resource codes with non-empty arrays of unique positive building IDs. Malformed or partial storage metadata is rejected instead of silently becoming zero-valued limits. This is input validation only; the original runtime formula for combining level, silos, and depot mappings remains unconfirmed, so resource-cap enforcement is still intentionally not enabled.

### Worker production multiplier precision guard

The preserved source configuration defines worker shifts at 5, 60, 240, and 480 minutes, with multipliers 0.25, 1, 2, and 3. The native catalogue parser now rejects a multiplier that cannot be represented exactly in thousandths instead of silently rounding it during import. This protects deterministic fixed-point calculations if source data changes. It does not establish whether the original runtime rounds final resource yields up, down, or by another rule; exact yield parity and offline accumulation remain open.

### Worker-save timestamp validation repair

Restored worker-production jobs now reject zero start timestamps and completion timestamps that are not strictly later than their start. This matches the timestamp requirements enforced when a new shift is assigned and prevents malformed persisted jobs from entering the live session. This is a source-level validation repair; no tests, builds, or device validation were run.

### Inventory and source building-upgrade milestone

Native world saves now contain a backwards-compatible inventory map keyed by original catalogue
item IDs. Inventory quantities are validated when saving and restored with older saves defaulting
to an empty inventory. The session can grant inventory entries for trusted reward/quest results.

Player building upgrades are now executable along the exact imported `upgrades_to` chain. The
transaction checks the target level, source/target definitions, target resource costs, exact
`inventory_ids` requirements, building footprint after rotation, map bounds, nearby buildings,
units and reserved movement destinations. It preserves the building instance ID and placement,
consumes the target's required resources/items atomically, applies the target definition, resets
its collection counter, and starts the target build timer. Instant upgrades grant target XP
immediately; timed upgrades award it only when construction completes. A building with a worker
production assignment cannot be upgraded until that assignment is claimed or otherwise released.

The session snapshot now exposes inventory quantities and separates upgrade unlock state,
resource affordability, inventory availability, and worker-assignment conflicts. Android has a
map-based upgrade command and the HUD shows inventory entry count and the number of currently
actionable upgrades. The native C ABI/JNI/Kotlin layers expose both upgrade and trusted inventory
grant operations. This is not yet a complete inventory/reward system: quests, collections, store
rewards and mission rewards still need to authoritatively create items in the native inventory.
No runtime tests or Android device validation were performed for this milestone.

Inventory now has paired checked grant/consume session APIs, with empty stacks removed and
overflow/underflow rejected. Both operations cross C ABI, JNI and Kotlin wrappers for later
mission, reward, and store integration. Building-upgrade readiness is exposed independently for
level unlock, resource affordability, required-item ownership, and active worker assignment.

### Original inventory catalogue and population metadata

The native catalogue now imports the 90 original inventory-item definitions (IDs, names, cash
prices and drop metadata). Every upgrade inventory requirement is checked against this catalogue,
and session grants, consumption, save restoration and upgrade transactions reject unknown item IDs.
Snapshot metadata includes names for currently owned and upgrade-required items without copying the
entire item catalogue into every frame.

Unit population costs and building `grants_population` / `raisePopulationCap` flags are imported.
The session reports player-owned unit population, completed-building housing contribution,
population-cap bonus buildings, and the source `MAX_POPULATION_PER_LEVEL` allowance. Android shows
the result as an estimate only. Training is not blocked by this estimate because the exact original
population formula still requires parity confirmation.

### First autonomous hostile-unit behavior

Simulation ticks now give idle hostile units using owner ID `2` a deterministic nearest-building target.
Units with an existing attack or movement order are left alone; player units (owner `1`) and
neutral owner-`0` scenario units remain command-driven. Target selection is stable by distance and
instance ID, so the result does not depend on hash iteration order. This is a first combat-AI slice,
not full opponent strategy: defensive-building fire, target priorities, retreat, unit-vs-unit combat,
and campaign spawn scheduling remain open.

### Full source build and training catalogues

The Android host now requests a versioned source-catalogue payload separately from the frequently
refreshed world snapshot. It contains all preserved building and unit definitions with the original
names, sprite keys, level requirements, costs, and building-store/category/display-order metadata.
The build palette is generated from the 166 original `in_store` building records and ordered by
their source category, subcategory, and display order. The training palette is generated from the
unit IDs exposed as trainable by currently placed, completed facilities, rather than a hard-coded
short list. Player placement is also guarded in the native session: definitions not present in the
original build store cannot be purchased through the player placement path; starter seeding remains
a separate trusted path. The Android host can display source thumbnails where the curated thumbnail
pack contains them, with text entries retained for definitions whose thumbnails are not yet packaged.

### Expanded original asset allow-list for the complete store

The explicit runtime SWF allow-list now contains 265 unique source files, up from 69. It covers
the original 166 in-store building definitions and the 75 unique unit definitions exposed by
those buildings' `trains_ids` relationships, while retaining the previously curated assets.
The matching thumbnail allow-list now contains 264 original images; one source definition has
no matching thumbnail in the preserved thumbnail directory and will use the text fallback.
The configured thumbnail package budget is 12 MiB; the currently listed thumbnails total about
3.3 MiB. The SWF extraction task is bounded to 265 files and 160 MiB aggregate extracted output.

The sprite catalog reader and renderer source-count ceiling are raised to 300 to accommodate
the 265 sprite sources plus the separate 24-entry FX catalog. GPU atlas/vector pixel ceilings
remain unchanged (10M sprite-atlas pixels, 2M FX-atlas pixels, 2.5M sprite-vector pixels,
600K FX-vector pixels, and separate shape-count limits). This expands the set eligible for
loading without requiring every asset to reside in GPU memory simultaneously. Asset extraction,
Android packaging, and device rendering have not been run as part of this source update.

### Building catalogue category navigation

The native catalogue now imports the original six building categories and their subcategory names.
Catalog JSON carries the source names alongside the original numeric IDs; the Android build palette
uses them to show each building's category path and generate category filters dynamically. The
palette can switch between all store entries and any category found in the source store data, with
the item row reset to its start after a filter change. Cards show the original resource cost,
footprint, and minimum level; unit cards show the source damage/range fields and population cost.
The building-store palette also includes live search by building name, category, or subcategory.
Search combines with the selected category filter and resets the horizontal item strip to its start.
The Android palette refreshes its available-unit list from the live native session whenever the
training palette opens, so newly completed training buildings expose their eligible units without
restarting the game. The build palette likewise refreshes level-locked labels when reopened while
preserving the active category and search query.

### Population estimate uses the original starting and maximum globals

The native catalogue now imports `START_MAX_POPULATION` (20) and `MAX_POPULATION_CAP` (175)
alongside `MAX_POPULATION_PER_LEVEL` (3). The HUD snapshot includes the base allowance and hard
ceiling, and its displayed capacity estimate includes the starting allowance before adding completed
housing, population-cap buildings, and the per-level allowance. The estimate is clamped to the
source maximum. It remains informational: the engine still does not block training against this
estimate until all original population exceptions and special unit cases are verified.
The training palette now has live unit-name search as well. Search results remain restricted to
units currently exposed by completed training facilities, and the list refreshes when the palette
opens so both the search and facility-unlock state reflect the live native world.
### Safer Android world-save persistence

Manual saves, Activity background saves, startup restoration, and explicit restore now go through
Android `AtomicFile`. Writes are committed only after the full byte array is written; a failed
write asks AtomicFile to restore its prior copy. Reads use the same recovery-aware API and enforce
the existing 16 MiB save ceiling while streaming, rather than trusting only the base file length.
This reduces the chance that an interrupted background save destroys the last usable world. No
save migration behavior or gameplay data format was changed.
The versioned native catalogue payload also carries all 90 original inventory definitions (name,
cash price, droppable flag, drop metadata and description). The Android inventory dialog resolves
owned IDs against that source catalogue and now shows the item's original description and cash
price alongside the owned quantity.
The building-upgrade dialog now includes the target level and the source construction duration,
formatted as hours/minutes/seconds (or "instant") before the player confirms an eligible upgrade.

## Source-parity gates recorded during follow-up review

The worker-yield implementation currently stores source multipliers as integer thousandths and computes each shift reward as `collect_amount * multiplier_milli / 1000`, using integer truncation. The preserved repository data reviewed so far does not independently establish whether the original client/server rounded, truncated, or carried fractional remainders across shifts. Keep this behavior explicitly provisional; do not change it to rounding or remainder accumulation until an authoritative original implementation or captured reference result is available.

The native save model now stores the original map-item owner on building instances as well as units and worker jobs. The preserved server defines owner IDs 0 (undecided), 1 (self), 2 (enemy), and 3 (neutral), and stores the building owner in the final map-item tuple field. Native saves created before the building-owner field was introduced remain readable and default missing building owners to the local player, preserving their previous single-player interpretation. New save validation rejects owner IDs outside the original range and verifies that worker-production jobs reference a depot owned by the same local player. Player move, collect, and upgrade actions reject non-player buildings; worker production and training only use player-owned depots/facilities. Player HUD readiness lists, silo metadata, and population contributions exclude enemy and neutral buildings. The scene packet now carries ownership for every building and unit, and enemy autonomous target selection is limited to player-owned buildings. This establishes ownership checks in the native session, but full legacy map/profile import must still read each original tuple's owner field instead of applying the single-player default.

The same evidence requirement applies to automatic/offline production and training durations: zero or absent source timing data is not a valid basis for inventing timers. These remain blocked on authoritative source behavior rather than being approximated in the native simulation.

## Research and objective-data audit

The preserved `config/main.json` contains a building entry named `Research Lab` (catalogue ID 256), but the reviewed native catalogue has no research-definition collection, technology prerequisites, research costs, research durations, or completion effects to import. The presence of the building and its display name is not sufficient evidence to implement a technology tree. Keep research progression disabled until those records or authoritative runtime behavior are recovered.

The same file contains a `goals` array with objective IDs, titles, hints, descriptions, and a numeric `reward` field. These records do not include machine-readable completion predicates, objective ordering/dependency rules, reward type, or a claim/consumption protocol. The legacy text descriptions mention actions, but parsing English prose into gameplay triggers would be brittle and could award rewards incorrectly. Treat these as presentation-only source records until trigger and reward semantics are recovered; do not automatically grant the numeric reward as a resource or experience.

The global configuration also exposes quest-related constants and reward arrays, but those alone do not define the full quest state machine, eligibility, progress events, or claim rules. A complete quest/campaign implementation remains blocked on the original mission definitions and transition behavior.

## Native goal catalogue presentation import

The native catalogue now imports the preserved `goals` records as presentation metadata (ID, title, hint, description, and numeric source reward) and includes them in the native catalogue JSON snapshot for the Android host. Duplicate/invalid IDs, missing titles, and negative or invalid reward values are rejected. This does not activate goal completion or award rewards: the legacy configuration exposes no machine-readable trigger predicates or authoritative reward type/claim protocol, so those mechanics remain gated pending source recovery. The catalogue test coverage records the expected 91 source goal entries and a known title/reward pair; tests have not been run as part of this change.

The Android host session layer now exposes the native catalogue's preserved goal presentation records through a typed `goalsCatalog()` accessor. It validates positive unique IDs, non-empty titles, and non-negative source reward values. This remains metadata-only: no completion state, event triggers, reward type, or claim action is inferred or enabled. A later source-only follow-up supersedes this metadata-only status for the locally verifiable single-player objectives documented below; unsupported social/legacy objectives remain gated.

## Offline goal-progress bounds

The offline adapter now rejects `set_goals` indices outside the number of goal records in the preserved source catalogue. This prevents malformed or oversized indices from extending the save's goal-progress array arbitrarily. The stored progress payload remains source-compatible and opaque; this validation does not invent completion triggers, completion semantics, or reward claims.

### SWF vector style-reference validation

The vector-shape extractor now rejects a shape when its edge records reference a fill or line style index that is not present in the accumulated style table. Previously, such records could be emitted with a generic `invalid-style-index` paint placeholder, leaving downstream renderers to interpret malformed geometry. The extractor now reports the affected shape as unsupported with a specific reason. A synthetic regression case covers an undefined fill-style reference; the test suite was not run.

### SWF timeline frame-count diagnostics

The timeline extractor now compares the number of parsed `ShowFrame` records with the frame count declared in the root SWF header and each `DefineSprite` header. The manifest exposes both declared and parsed counts plus a boolean match indicator for each timeline. Mismatches are reported as diagnostics rather than silently accepted as matching; extraction remains available so source assets can be audited without discarding their parsed timeline data. Synthetic regression cases cover root and nested-sprite mismatches. Tests were not run.

### SWF line-gradient validation

The DefineShape4 line-style fill parser now rejects gradient fills with zero stops, matching the validation already applied to shape fill arrays. Focal-gradient values use the bounded signed-UI16 reader so truncated payloads produce a domain-specific `ShapeError` instead of leaking a low-level struct unpack exception. Synthetic cases cover zero-stop line gradients and missing focal-point data. Tests were not run.

### SWF inspector decompression limits

The general SWF inspector now applies explicit compressed-input and decoded-size limits before parsing. CWS inflation is capped at the declared body size plus one byte and validates stream completion and trailing data. ZWS parsing validates the compressed payload length and dictionary size, uses bounded LZMA decompression, and checks completion/trailing data. Synthetic cases cover oversized declared output and CWS output exceeding its declared size. Tests were not run.

### Bounded SWF bitmap-tool input reads

The bitmap extractor's command-line entry point now reads at most the configured SWF input
limit plus one byte before rejecting oversized files. The in-memory parser retains its
independent size guard, while the CLI no longer loads an arbitrarily large source file before
that guard can run. Synthetic tests cover both an input exactly at the limit and an input
one byte beyond it. Tests and builds were not run for this update.

### SWF extractor bounded input and output budgets

The standalone shape and timeline command-line tools now use the shared bounded SWF reader, matching the bitmap tool's input ceiling. Batch extraction also reads each source through that reader after its initial size check, so a source that grows between metadata inspection and opening cannot bypass the limit. Bitmap extraction enforces a cumulative output budget before writing JPEG/PNG payloads and its manifest; the batch runner supplies the remaining aggregate allowance and checks serialized shape/timeline manifests before committing a namespace. Timeline manifests now have an explicit encoded-size ceiling. Regression tests cover bitmap output rejection, timeline manifest rejection, and a batch that must skip an asset when its output would exceed the configured budget. Tests and builds were not run for this update.

### Atomic bounded asset packaging and SWF inventory probe

The curated audio and UI packagers now validate the entire allow-list and aggregate byte budget before publishing output. Files are read through bounded streams with file-identity/change checks, generated into a sibling staging directory, and swapped into place only after the complete package and manifest are ready; a failed package leaves the previous output directory intact. Existing output symlinks and non-directory destinations are rejected. The asset inventory now ignores symlinked files and probes only a small bounded prefix of compressed CWS data to read frame metadata, while rejecting impossible or oversized declared SWF lengths before decompression. Regression tests cover preservation of prior audio/UI packages after invalid inputs, complete replacement after success, bounded CWS probing, and symlink exclusion. Tests and builds were not run for this update.

### SWF timeline parser early record budgets

Timeline parsing now enforces aggregate limits while records are being decoded: at most 250,000 display events, 100,000 frames, and 50,000 nested sprites per source. These checks run before appending each event/frame or entering another sprite timeline, complementing the existing tag/depth and final-manifest byte ceilings. Synthetic regression tests cover all three early-stop paths. Tests and builds were not run for this update.

### SWF bitmap identity and vector edge budgets

Bitmap extraction now rejects duplicate character IDs instead of allowing later tags to overwrite files emitted for earlier definitions. Vector-shape parsing applies the aggregate edge allowance incrementally while decoding each shape, rather than waiting until a complete large shape has already been materialized. The per-shape allowance is 100,000 edges and the per-file aggregate allowance is 200,000 edges, in addition to the existing output-byte ceiling. Regression tests cover duplicate bitmap IDs and an aggregate shape-edge limit reached mid-parse. Tests and builds were not run for this update.

### Transactional SWF namespace and bitmap CLI publication

Standalone bitmap extraction now builds the complete result in a sibling staging directory and only replaces the destination after all bitmap payloads and the manifest have been written. The input file and destination paths may not overlap, and symlink/non-directory output destinations are rejected. Batch extraction now backs up an existing namespace until the staged replacement succeeds, restoring the previous namespace if publication fails; its top-level catalogue manifest is written through a flushed, fsynced temporary file and atomic rename. Regression tests cover successful replacement and rollback after a simulated namespace publication error. Tests and builds were not run for this update.

### Native building ownership and player authorization

The native world now persists each building's original map-item owner (0 undecided, 1 self, 2 enemy, 3 neutral) and includes the owner in renderer scene items. Older native saves without this field default to owner 1 for backwards compatibility; invalid owner values are rejected. Move, collect, and upgrade commands now require player-owned buildings. Worker shifts require a player-owned depot and worker, training requires a player-owned facility, and player-facing worker/training entry points reject non-player owner IDs. Worker-production restore validation checks worker/job/depot ownership together. Player-facing collection, construction, worker, training, silo, upgrade and population snapshot data filters out enemy and neutral buildings. Enemy autonomous targeting is restricted to player-owned buildings. Regression tests cover legacy save defaults, invalid owner values, enemy-building action rejection, enemy facilities/depot rejection and player snapshot filtering. Full import of the original legacy map remains open; that importer must preserve the eighth tuple element instead of relying on the default owner. Tests and builds were not run for this update.

### SWF End-tag and timeline termination validation

Bitmap/shape tag traversal and timeline decoding now require a valid End tag for the root stream and every nested sprite stream. End tags carrying a payload are rejected rather than silently accepted. This closes the path where truncated/malformed SWF streams could appear to have been completely parsed. Synthetic tests cover missing root End tags, missing nested-sprite End tags, and End tags with illegal payload bytes. Tests and builds were not run for this update.

### SWF inventory RECT offset correction

The bounded asset inventory now computes the SWF frame-header offset using the four signed RECT coordinates exactly once each, matching the shared bitmap/timeline parser. This corrects the prior doubled bit-width calculation for non-zero RECT coordinate widths. A regression test uses a two-byte non-zero-width RECT and verifies the extracted frame rate and declared frame count. Tests and builds were not run for this update.

### Bounded ZWS metadata probing

The source asset inventory now reads ZWS LZMA properties and inflates only the first 64 decoded SWF bytes needed to locate frame metadata. It validates the compressed-length field against the actual file size, rejects invalid LZMA properties, and limits the dictionary to 256 MiB before constructing the decoder. Regression tests cover successful ZWS frame metadata extraction, oversized dictionary rejection before decoder creation, and compressed-length mismatch. Tests and builds were not run for this update.

### Ownership-aware scene and autonomous targeting regression coverage

Native regression cases now assert that an owner-2 autonomous unit does not select enemy- or neutral-owned buildings when choosing a target, while the scene packet preserves the original owner values for every rendered structure. Session snapshot coverage also verifies enemy/neutral objects remain visible in the scene while being excluded from player-only silo, collection, and training affordances. Tests and builds were not run for this update.

### SWF character-definition ID integrity

The shape extractor and timeline parser now reject repeated character IDs within shape definitions and sprite definitions. Batch extraction additionally checks a shared ID namespace across bitmap definitions, supported/unsupported shape records (including known morph definitions), and nested sprites before publishing assets. A collision fails the source instead of allowing one character definition to overwrite another at runtime. Regression tests cover duplicate shapes, duplicate sprites, and a bitmap/shape ID collision. Tests and builds were not run for this update.

### Typed legacy map-item extraction for migration

The offline save layer now exposes a validated, deterministically ordered view of original map-item tuples. It reads item ID, coordinates, timestamp, orientation and owner (IDs 0-3), while retaining the complete raw tuple, stored-item array, attributes object, and any trailing future fields. Invalid tuple shapes, non-integer core fields, negative coordinates, invalid orientations, and unknown owner IDs are reported without mutating the original save JSON. A regression test reads the real initial-village fixture (40 map entries, including both owner-1 and owner-3 records) and verifies the exact owner distribution and coordinate range. This is an import foundation, not yet a native-world importer: map-size/expansion semantics, stored-unit interpretation, unknown catalogue entries, terrain/walkability and legacy profile state still require dedicated conversion rules. Tests and builds were not run for this update.

### SWF timeline tag-payload size ceiling

The timeline tag-header parser now enforces the same 64 MiB per-tag payload ceiling as bitmap and shape traversal before parsing nested placement data or strings. A regression test reduces the limit and verifies oversized labels are rejected at the tag boundary. Tests and builds were not run for this update.

### Full preserved village-map format audit

A source-level audit of all 31 preserved village and quest JSON files covered 12,954 map entries. Every inspected map item uses the original eight-element tuple, with a stored-item array, an attributes object and an owner field; observed owner IDs are 1 and 3, orientation values are 0, 1 and 2, and map coordinates reach 99 on both axes. A regression case now also reads a larger 841-item quest map and checks its 840 player-owned and one neutral item. Native map import remains blocked on source map-size/expansion semantics and a conversion of world coordinates/terrain into the current runtime grid. Tests and builds were not run for this update.

### Legacy expansion-cell metadata for map conversion

The legacy offline API now exposes the recorded expansion IDs per map and a candidate 1-based row-major 10×10 cell ID derived from map-item coordinates (metadata only, not an authoritative placement or unlock rule). The mapping was checked against the initial village: all 20 owner-1 structures map into the recorded expansion set [35, 36, 45, 46]. Expansion lists are validated for unique positive IDs representable by the stored u16 view; coordinates outside the observed 0–99 grid return no derived tile rather than being clamped. This is metadata for importer planning only; it does not yet enforce placement rules or prove the original client’s complete unlock/neighbour logic. Tests and builds were not run for this update.

### Atomic shape and timeline manifest writes

The standalone shape and timeline command-line tools now share a synced, sibling-temporary-file writer. Existing manifests are replaced only after the complete UTF-8 JSON is written and fsynced; failed replacements leave the previous file intact, and output symlinks are rejected. Both tools also reject using the input SWF itself as the manifest destination. Regression cases cover successful replacement, rollback after a synthetic rename failure, and symlink destinations. Tests and builds were not run for this update.

### Unit owner ID validation

Unit creation and native save restoration now reject owner IDs outside the same preserved 0–3 player range used by buildings. This protects the existing unit-owner field from malformed state and keeps enemy/neutral ownership available for scenario maps. Regression coverage checks the live spawn path and corrupt-save rejection. Tests and builds were not run for this update.

### Lossless typed legacy map snapshots

The offline save adapter now exposes a combined map snapshot containing (1) the full original map-level JSON fields except the separately parsed `items` object, (2) validated unique expansion IDs, and (3) numerically sorted typed map items with the complete raw tuple retained. This keeps map resources, world IDs, level/XP, stores, mission state, future map keys and other unknown map metadata available to later conversion code without inventing field semantics. A synthetic regression case verifies unknown map metadata survives the typed extraction and that the item dictionary is separated into typed records. This still does not convert a legacy map into the runtime world; coordinate size, expansion unlocks, occupancy, terrain, stored-item interpretation and catalogue-ID mapping remain separate source-parity tasks. Tests and builds were not run for this update.

### Legacy map item IDs versus the preserved item catalogue

A complete ID audit compared all 12,954 map-item tuples across the 31 preserved village/quest files against the 778 records in `config/main.json`'s `items` catalogue. Of those map entries, 11,409 match catalogue type `b` (building), 1,530 match type `u` (unit), and 15 entries across 10 distinct IDs have no matching `config.items` record: 302 (4 occurrences), 1315, 1343, 1408, 5000, 5001, 5004, 5005, 5007 (3 occurrences), and 5008. The typed legacy reader deliberately keeps these IDs and their raw tuples/attributes instead of dropping them or guessing their meaning. A synthetic regression case covers unmatched IDs 302 and 5007. These entries must be resolved from original visual/mission definitions before native rendering or interaction is assigned to them. Tests and builds were not run for this update.

### Complete lossless legacy profile view

`LegacySave::profile_snapshot()` now groups the original top-level unknown fields, the complete `playerInfo` object, the complete `privateState` object, and every validated typed map snapshot. Player and private-state fields remain raw JSON by design; unknown profile settings, quest timers, research timestamps, inventory maps, and future keys are not converted or discarded until their gameplay semantics are established. A regression fixture verifies custom root/player/private/map fields survive alongside typed map items. This creates a unified migration input but does not yet translate those raw profile systems into native progression or resource rules. Tests and builds were not run for this update.

### Typed legacy resource-balance snapshot

The legacy adapter now reads the seven preserved balance values together as a typed snapshot: map-scoped XP/gold/wood/oil/steel, player-scoped cash, and private-state mana. It deliberately keeps cash and mana in their original sections rather than pretending mana is a native resource. A regression fixture verifies the source-field mapping and values. Native economy import still needs explicit rules for the relationship between legacy map balances, player-level balances, and the Native resource bundle; the new view only preserves their exact source locations. Tests and builds were not run for this update.

### SWF batch source/output directory isolation

The batch extractor now canonicalizes source/output paths and rejects any overlap: output cannot be the source directory, a descendant of it, or an ancestor containing it. This prevents prior extraction namespaces/catalogues from replacing or mixing with preserved source assets. A regression test covers all three overlapping path forms and verifies the original SWF remains unchanged. Tests and builds were not run for this update.

### Atomic source inventory manifest publication

The asset inventory CLI now refuses to write its report into the source tree, preventing the generated manifest from becoming an input asset on later runs or overwriting an existing source file. Reports are written with the shared synced atomic text writer, so a failed write does not truncate a previous inventory. Regression coverage checks source-root and child-path rejection. Tests and builds were not run for this update.

### Unified 16 MiB native save ceiling

The Rust save encoder and decoder now enforce the same 16 MiB byte limit already used by Android AtomicFile persistence and the C ABI. Decode checks the input byte count before parsing JSON; encode returns a typed `PayloadTooLarge` error instead of handing Android an oversized save. The FFI maps this condition to a dedicated status, and JNI translates it into a specific Android `IllegalStateException` rather than an unexplained null payload. Regression tests exercise both encoding and pre-parse decoding limits using small injected limits. Tests and builds were not run for this update.

### SWF stream termination is exact

The SWF tag walker and timeline parser now require the End tag to be the final record in each containing stream. Bytes after End are rejected for the root movie and nested sprites instead of being silently ignored. Regression tests cover trailing bytes in root bitmap/timeline streams and inside nested sprite streams. Tests and builds were not run for this update.

### Preserved resource balance behavior from the source server

The original server's `apply_resources` applies map XP/gold/wood/oil/steel, player cash, and private-state mana independently, flooring each balance at zero. This server function contains no upper resource-cap enforcement. The native import layer therefore preserves the source balance locations separately and does not enable a guessed storage ceiling; the exact silo/depot cap remains dependent on client-side behavior that has not yet been recovered.

### Optional legacy map collections are preserved

The lossless map snapshot now distinguishes a missing `items`/`expansions` field from an explicitly present empty collection. Scenario maps that omit these optional fields no longer make `profile_snapshot()` fail, and their exact absence remains represented as `None`; malformed present fields are still rejected. Regression coverage includes both an ordinary empty map and a map omitting both collections. Tests and builds were not run for this update.

### Atomic legacy resource-delta updates

The offline compatibility adapter now stages all map XP/gold/wood/oil/steel, player cash, and private-state mana changes on a cloned document and commits only when every field update succeeds. Missing fields or positive arithmetic overflow no longer leave earlier balance groups partially changed. Balance arithmetic uses checked addition and retains the original non-negative floor. Regression cases cover cross-scope updates, zero-floor behavior, overflow in the later cash update, and full document rollback. Tests and builds were not run for this update.

### Stale autonomous enemy target repair

Enemy units now validate an existing target against the same ownership rule used for new autonomous target selection. A saved/previous order pointing at an enemy-owned, neutral-owned, or removed building is cleared before the deterministic nearest player-owned target is selected. Owner checks now use the preserved player constants rather than numeric literals. A regression case begins with an enemy unit targeting an enemy-owned building and confirms it reacquires the player-owned building. Tests and builds were not run for this update.

### 31 December 2026 — source-only maintenance

The following maintenance changes were committed directly to `main` after the latest source review:

- Removed a duplicate `Serialize` derive on the native goal-catalogue snapshot type.
- Replaced hard-coded Android worker shift labels with values read from the native catalogue's `production_options` snapshot.
- Reused native Android board geometry and direct GLES position/color buffers across frames; the projected 20×20 board mesh is now rebuilt only after a camera or viewport change.
- Reused construction-progress geometry and solid-render buffers to reduce recurring per-frame allocations.
- Refreshed the native-engine and Android-host README status/counts to match the 265 selected runtime sprite sources, 264 source-matched thumbnails, 42 UI/campaign images, 24 combat-FX sources, and 21 audio files.

These are source-level changes only. No Rust compilation, Kotlin/NDK/Gradle build, test suite, emulator run, device validation, or APK packaging was performed. Their runtime behavior and performance impact therefore remain unverified.

### 1 January 2027 — native ownership rules and camera navigation

The native player-command boundary now verifies unit ownership before accepting move or attack orders. Enemy-owned units cannot be controlled through the player session, and player-owned units cannot be ordered to attack player-owned buildings. Dedicated C ABI status codes are mapped to Arabic Android feedback. Android scene hit-testing now selects only player-owned units. The session source also includes regression coverage for enemy-unit control, friendly-fire rejection, and valid attacks against enemy buildings.

The Android isometric camera now clamps its center using the actual viewport and zoom extents after pan, zoom, and surface resize, preventing gestures from moving the playable map completely off-screen.

The regression tests were added as source only and were not run. No Rust/Kotlin/NDK/Gradle compilation, emulator run, physical-device validation, or APK build was performed.

### 1 January 2027 — animated renderer allocation reduction

The native GLES2 renderer now reuses one bounded timeline geometry accumulator and one direct vertex buffer across animated sprite batches. It writes transformed sprite vertices directly, avoiding per-sprite corner/position arrays and intermediate packed-array copies. Vector-shape timeline instances reuse the same direct buffer. Timeline batch page/color state is compared in primitive fields rather than allocating a batch-key object for each sprite. The batch remains capped at 500 display-list instances per timeline frame.

This is a source-level allocation reduction only; frame-time, garbage-collection, and visual results remain unmeasured until an authorised Android runtime validation.

### 1 January 2027 — CI failure source corrections and manual gating

Earlier source pushes unexpectedly triggered three GitHub Actions workflows because their original configuration listened to changes under `android/**`. The recorded runs exposed these source issues:

- Native engine compilation: `NativeCatalogSnapshot` lacked `Serialize`; the engine test also called mutable `snapshot_json()` through an immutable restored binding.
- Offline-core tests: an assertion compared `Option<Vec<LegacyMapItem>>` to `None`, unnecessarily requiring `LegacyMapItem: PartialEq`.
- Android native-host compilation stopped at the same native-engine serialization error before Kotlin/native-host compilation completed.

Source corrections were committed directly to `main`: add `Serialize` to `NativeCatalogSnapshot`, make the restored test session mutable, and use `is_none()` for the optional legacy map-items assertion.

All three workflows (`android-offline.yml`, `native-engine.yml`, and `native-host.yml`) were changed to manual `workflow_dispatch` only. APK packaging remains additionally gated by its explicit boolean input. This prevents ordinary source pushes from launching tests or builds before approval.

The recorded earlier CI runs failed before these corrections. They were not rerun after the fixes. No APK was produced. A previously started host compile completed with failure from the same missing `Serialize` derive; the available GitHub connection did not expose a workflow-cancellation operation.

### 1 January 2027 — atomic native simulation ticks

The Android-facing native session now advances a simulation tick on a cloned world and commits it only after every unit's movement/combat processing succeeds. Worker-job cleanup and combat-event publication are also committed only after the complete tick succeeds. This prevents a pathfinding error on a later unit from leaving earlier movements, destroyed buildings, worker jobs, or the world tick partially committed.

A regression test was added for a tick in which one unit has a valid short movement and a later unit has no route to its enclosed destination. It asserts that the entire tick remains unchanged on failure. This is source-only coverage; it has not been run.

### 1 January 2027 — ownership-aware Android building selection

Android building hit-testing now uses owner metadata from the native scene snapshot. Building relocation, worker assignment, upgrading, and resource collection select player-owned buildings only. Attack targeting filters out player-owned buildings and resolves enemy/neutral structures instead. Native Rust ownership/friendly-target validation remains authoritative; these UI filters reduce avoidable rejected commands and make target selection clearer.

### 1 January 2027 — pathfinding and Android renderer allocation improvements

The native A* pathfinder now builds a reusable occupancy index for building footprint cells, unit positions, and active movement targets. It reuses that index across all four candidate approach routes when a unit moves toward a building, while preserving deterministic neighbour order and the existing start/goal occupancy exceptions. Source-only regression coverage was added for those endpoint rules.

The Android GLES renderer now reuses selection-highlight geometry and projected-point scratch arrays, sends highlight geometry through the existing solid-render buffers, and writes fallback timeline/atlas sprite vertices directly into the reusable timeline buffer. Construction progress bars now write scalar vertices into the shared geometry accumulator instead of creating multiple temporary point/color arrays. Runtime sprite selection hit-testing also uses the existing sprite-key index rather than scanning the asset list for each candidate.

The Android session caches immutable building/unit catalogue costs after their first read, while reading current resource balances from the live native snapshot for each affordability decision. This avoids repeatedly parsing the full catalogue without allowing stale resource balances to affect purchase availability.

These changes are source-level optimisations and have not been compiled, benchmarked, tested, or visually validated. No emulator/device run or APK build was performed.

The renderer/JNI follow-up adds a projection entry point that writes screen coordinates into a caller-owned two-float array. The renderer now reuses dedicated projection scratch arrays for selection highlights, timeline batches, vector shapes, atlas sprites, and construction bars, avoiding new JNI result arrays in those repeated draw paths. Session status aggregation also counts workers/jobs and finds nearest completion times with direct loops instead of allocating temporary mapped/filtered lists. Combat-effect and sprite-hit lookups use the existing runtime sprite-key index.

This follow-up is likewise source-only and remains uncompiled and unmeasured pending explicit validation approval.

### 1 January 2027 — authoritative population-cap enforcement

Training now enforces the same source-derived population-capacity calculation already exposed in the Android world snapshot. The calculation is shared between the training command and UI snapshot, including the original starting allowance, completed housing, population-cap buildings, per-level allowance, and configured hard cap. Training beyond available population is rejected inside the Rust session with a dedicated C ABI status and Arabic Android feedback; the UI check is no longer the only protection.

A source-only regression case fills the level-one allowance, confirms the native training command is rejected without spending resources or creating a unit, then adds a source-defined house and confirms training succeeds within the increased capacity. Tests, compilation, emulator/device validation, and APK packaging were not run.

### 1 January 2027 — worker production claim integrity

A completed worker shift now verifies the live worker still exists, retains its assigned owner and harvesting role, and that its original production building still exists, remains owned by the same player, and still has the resource-production capability recorded by the job. A removed worker or destroyed depot can no longer yield a completed reward during the interval before normal simulation cleanup. Rejected claims do not credit resources or consume the saved job; the normal simulation cleanup continues to remove orphaned jobs.

Source-only regression coverage exercises both the removed-depot and removed-worker cases. Tests and builds were not run.

### Native gameplay completion across Rust core, C ABI/JNI, OpenGL ES 2.0, and Android UI

The remaining native gameplay pillars were implemented across `android/native-engine`, `android/native-host/app/src/main/cpp`, and `android/native-host/app/src/main/java/com/socialwars/nativehost`:

1. **Economy, Storage Caps, Timed Training Queue & Batch Collect**:
   - Added storage cap tracking and silo bonus computation (`storage_limits()`, `storage_caps_active` enforced cleanly via `checked_add_capped` with cash uncapped).
   - Added elapsed offline/wall-clock settlement (`settle_timers`), timed `TrainingQueueItem` enqueueing/cancellation (`enqueue_training`, `cancel_training`) with resource refunds, and atomic batch collection (`collect_all_ready`) across completed buildings and ready worker shifts.
   - Added Cash Store inventory item purchases (`buy_inventory_item`) and one-time quest/goal gold claiming (`claim_goal`).

2. **Combat, Unit Domains, Defensive Turrets & Smarter AI**:
   - Added `UnitDomain` (`Ground`, `Air`, `Naval`) parsed from catalogue properties, allowing Air units to fly over building footprints while Ground/Naval units use `find_path_for_domain` with deadlock-avoiding transient step-aside routing.
   - Added unit-vs-unit combat (`order_attack_unit`, `resolve_unit_attack_with_stats`), autonomous guard/hostile targeting for combat units, and defensive turret/bunker auto-fire (`building.attack_damage` / `attack_range`) emitting combat events (`attacker_is_building`, `target_is_unit`, `target_destroyed`).

3. **Offline Campaigns & Missions (`src/campaign.rs`)**:
   - Implemented 6 offline campaign stages (`1..=6`) with enemy bases/garrisons mapped on campaign grids (18×18 to 22×22), level unlock gates, home-empire snapshot backup/restoration (`ActiveCampaignState`), live victory/defeat tracking, and non-repeatable first-clear resource/XP rewards (`start_campaign`, `finish_campaign`).
   - Note: The 6 offline stage enemy layouts and progression curve are native-engine definitions aligned with `config/main.json` building/unit IDs.

4. **Research Lab & Upgrades (`src/research.rs`)**:
   - Implemented an 8-technology Research Lab tree (`damage_1`, `damage_2`, `armor_1`, `armor_2`, `range_1`, `training_1`, `turrets_1`, `elite_doctrine`) with prerequisites, minimum levels, costs, durations, XP rewards, and live stat scaling for unit damage, health, attack range, training speed, and turret damage (`start_research`).
   - Note: The 8-tech Research Lab tree is a native-engine definition aligned with native simulation combat/training multipliers.

5. **Persistence v2, Legacy 8-Tuple Import (`src/legacy_import.rs`) & Multiplayer Command Envelope**:
   - Bumped `ENGINE_PROTOCOL_VERSION` to `2` while keeping `MIN_SUPPORTED_SAVE_VERSION = 1` for backward compatibility, persisting training queues, research jobs/completions, campaign progress/backup, goal claims, command sequence, and storage-cap state.
   - Added native legacy save import (`Session::from_legacy_json` and `sw_session_load_legacy`) supporting Flash/`offline-core` 8-tuple map items (`buildings`, `units`, `owner` preservation, map balances, `cash`, `inventory`, `expansions`), exposed via Android `ACTION_OPEN_DOCUMENT` / JSON paste import.
   - Added sequenced `CommandEnvelope` / `CommandReceipt` verification (`apply_verified_command_json`) with replay protection and deterministic 64-bit FNV-1a `world_checksum()`.

6. **OpenGL ES 2.0 Rendering & Native Android UI**:
   - Added isometric depth sorting (`worldX + worldY`, `worldY`, `layer`, `instanceId`), dynamic campaign grid resizing (`4..=64`), Air unit vertical lift + ground shadows, unit/building HP bars, enemy/neutral footprint borders, turret/death FX & SFX, and a 2-step building placement footprint preview overlay (preview/rotate/confirm/cancel).
   - Added UI dialogs and controls for Campaigns + active battle banner, Research Lab, Training Queue toggle + management, Batch Collect (`تحصيل الكل`), Cash Inventory Store purchases, Goals claiming, Storage cap HUD formatting (`current/limit`), and Legacy Save Import.

Source-only verification status: all Rust, C header, C++ JNI, and Android Kotlin edits were cross-checked at the source level; **no `cargo test`, Gradle compilation, emulator run, or APK build was executed**, in accordance with project constraints.

### Single-player completion pass (economy guards, 12-stage campaigns, 14-tech Research Lab, SWF morph/filter/clip support & Android UI)

1. **Research & Economy Hardening (`research.rs`, `session.rs`, `ffi.rs`, `native_bridge.cpp`, `NativeGameSession.kt`, `SocialWarsSurface.kt`)**:
   - Expanded the Research Lab tree to 14 technologies with prerequisites, dedicated Research Lab (`256`) enforcement for advanced tiers, `collection_bonus_pct` economy scaling (up to +30%), and `cancel_research()` / `sw_native_session_cancel_research` full resource/inventory refunds.
   - Enforced active-campaign home-empire mutation guards (`CampaignActive`), re-chained timed training queues with facility ownership checks, added startup `offline_summary` telemetry (preserving `schema_version = 12`), and imported `completed_research`, `completed_campaigns`/`questsRank`, `claimed_goals`/`completedGoals`, and `last_active_unix_seconds` in `legacy_import.rs`.
   - Added deterministic rule-based progress evaluation (`evaluate_goal_progress`, `GoalNotCompleted` / `-54`) before claiming goal gold rewards.

2. **12-Stage Campaigns & Air/Combat AI (`campaign.rs`, `lib.rs`)**:
   - Expanded offline campaigns from 6 to 12 progressive stages (`1..=12`) with sequential `prerequisite_stage_id`, level gates, wider 4-column `deploy_zone` arrays, and non-repeatable first-win rewards.
   - Enabled Air unit flight over building footprints (`order_unit_move_for_domain`), standoff ranged routing (`attack_range`), transient sidestep collision avoidance (`step_aside_toward`), `attack_cooldown` enforcement, anti-air Rocket Launcher prioritization (+50% damage bonus), and autonomous hostile target prioritization.

3. **SWF Asset Extraction, Allow-Lists & GLES2 Renderer (`tools/`, `runtime-*.txt`, `NativeVectorShapeLoader.kt`, `NativeTimelinePlayer.kt`, `SocialWarsRenderer.kt`)**:
   - Implemented `DefineMorphShape`/`DefineMorphShape2` start+end edge/style extraction in `swf_extract_shapes.py` (with bounded `endBitmap` rasterization and per-ratio endpoint cross-fading plus interpolated bounds in `SocialWarsRenderer.kt`; true vertex interpolation remains open), fixed gradient bounds and `swfMatrix` twip translation, and added `swf_timeline.py` `_parse_filter_list` parsing while preserving opaque fallback compatibility.
   - Added animation-state segment selection (`idle`/`move`/`attack`/`die`), GL blend mode switching, and `GL_SCISSOR_TEST` clip-rect support in `NativeTimelinePlayer.kt` and `SocialWarsRenderer.kt`, fixed Air unit (`layer == 2`) hit-testing/FX/selection parity, and expanded `runtime-ui-assets.txt`, `runtime-audio-assets.txt`, `runtime-fx.txt`, and `NativeAudioAssets.kt`.

4. **Android Native UI (`MainActivity.kt`)**:
   - Added startup & save-restore Offline Resume Summary dialogs (`help_island_image.jpg`), automatic one-shot Campaign Victory/Defeat outcome modals (`WIN_MEN.jpg` / `LOOSE_MEN.jpg`), 12-stage Campaign cards with `chapters/chapter_1..12.jpg` thumbnails and enemy garrison counts, Research Lab collection-bonus display + active research cancellation, and Goal progress bars (`ProgressBar` + claimable-first sorting + `goals/1..10.png` icons).

Source-only verification status: all modifications across Rust, C ABI, C++ JNI, Python SWF tools, and Android Kotlin were statically reviewed without running builds, tests, or APK packaging.

### 1 January 2027 — source-backed farm, decoration and wonder objectives

- Added typed source-property flags for `farm`, `decoration`, and `wonder` building records. Goal progress no longer treats the broad 129 subcategory as proof of a farm or 411 as proof of a decoration.
- Goal 3 now requires a worker production job on an actual source-marked farm. Goals 4/36 count distinct farm buildings that have been collected, not repeated collections from one field. Goal 22/23 use the source armor property to distinguish light-archer facilities and units. Goal 28 counts only buildings marked `decoration`; wonder milestones count only source-marked `wonder` buildings.
- Added catalogue-parser and native-session regression cases for factory-vs-farm classification, farm-worker assignment, decoration construction, and multi-stage wonder counts.
- The source catalogue contains Cow (64) and Sheep (63) inventory items, but both can also be purchased; inventory possession is not proof of capture. Capture, ranch-deposit, and bring-animal objectives remain unavailable until an authoritative resource-drop/capture event is wired into the native session.

Source-only implementation; no test suite or build was run.

### 1 January 2027 — atomic multi-unit movement

- Added a verified `order_move_group` command for 2–16 player-owned units. The engine reserves distinct nearby destination cells around the chosen point and applies all orders against a private world copy; if any member is invalid or cannot receive a destination, no partial group order is committed.
- Added bounded group-selection mode to the Android surface, visible selection outlines for every selected unit, a separate confirm step, and a map tap to issue the shared order.
- Persisted the count of successful group-move orders, included it in the world checksum and quest snapshot, and connected it to original Goal 29. The Goals panel displays the progress counter.
- Added regression cases for distinct targets, save/restore, objective progress, and all-or-nothing rejection when a selected unit is not player-owned. Tests remain unrun.

Source-only implementation. No compile, test execution, emulator/device validation, or APK build was performed.

### 1 January 2027 — persistent local empire identity

- Added a native verified command to set the local empire name, with trimmed input, a 24-character limit, and rejection of blank/control-character values.
- Persisted the empire name in the native world with backwards-compatible empty defaults for older saves; included it in the deterministic world checksum and exposed both name and command sequence in the Android snapshot.
- Added the Android economy-panel editor and bound original Goal 31 to the persisted empire-name state. Successful naming is automatically saved.

Source-only implementation. Compilation, test execution, emulator/device validation, and APK packaging remain deferred until approval.

### 1 January 2027 — verifiable single-player goals and lifetime progress

- Replaced the goal-description keyword heuristic with explicit source-catalogue mappings for supported build, population, worker, training, farm, tree-harvest, decoration, wonder, market, and facility objectives. Target counts are read from goal titles only; unrelated numbers in hints/descriptions can no longer inflate requirements.
- Objectives whose original actions are not implemented in the offline native slice (friend visits, new map-purchase interactions, animal capture, stone extraction, Gold Mine/Gold Vein harvesting, Troll hunting where no Troll definition exists, and other social-era actions) remain unclaimable rather than being completed by unrelated buildings. Historical permanent map-expansion progress is imported from the original selected map's unique expansion IDs, subtracting its four starter plots, and supports the original expansion milestones.
- Added backwards-compatible lifetime resource totals, collection-event counts, per-unit completed-training history, tree-harvest counts, enemy building/unit destruction counts, and troll defeat counts. Tree milestones count only the original Tree/Trees resource nodes; ordinary wood factories do not count as trees. These are recorded from successful native collection/worker reward paths and player-caused combat destruction events, then used by supported quest objectives. Training goals count completed player training rather than seeded/imported starting units; building goals now use source subcategories and exact training-facility links.
- Added the new durable counters to the deterministic world checksum. Added source regression cases for objective specificity, lifetime counter save/restore, old-save defaults, and player-caused combat progress.
- Android audio settings now expose independent persisted volume sliders for sound effects and background/battle music.

All changes in this section are source-only. Tests, compilation, emulator/device validation, and APK packaging remain unrun.

### 1 January 2027 — legacy permanent expansion progress

- Legacy import now reads the selected map's `expansions` array, de-duplicates positive plot IDs, and stores the count beyond the four original starter plots in a backwards-compatible world counter.
- Goals 43, 53, 65, 78, and 89 use that counter; the Goals panel displays the imported number. The import regression fixture covers duplicate IDs, starter-plot subtraction, goal thresholds, and selected-map identity.
- This restores historical progress only. New land purchases, adjacency checks, expansion costs, and save-time expansion unlocks are still not implemented in the native single-player engine.

Source-only implementation. Tests and builds remain unrun.

### 1 January 2027 — movement preflight and reward accounting

- Single-unit and group move commands now preflight a route using the same deterministic path-search budget used by the simulation tick. They reject fully blocked destinations before mutating unit targets; group commands remain all-or-nothing.
- Added source-only blocked-corridor regression cases for both single and multi-unit orders, verifying no movement targets or counters change after rejection.
- Goal reward claims now return the actual capped gold amount credited to the world, rather than the nominal catalogue reward when storage headroom is smaller. The Android Goals panel therefore displays the amount actually received.
- Tightened the light-archer objectives: only source units without the original armor property qualify, and the archery facility must train at least one such unit. Corrected fixture initialization for the new source-classification flags.

Source-only changes. No Rust tests, compilation, Android/Gradle build, emulator/device run, or APK packaging was performed.

### 1 January 2027 — bounded audio residency and safe legacy map sizing

- SoundPool now keeps a least-recently-used cache of at most 36 decoded effects. Evicted effects remain available in the packaged 140-file audio library and are verified/reloaded on demand.
- Legacy map dimensions now use saturating coordinate arithmetic before the 20–120 cell clamp, preventing malformed extreme coordinates from overflowing during import.
- These changes are source-only and await authorized compilation and device verification.

### 1 January 2027 — legacy JPEG reconstruction and source parity notes

- Added support for SWF `JPEGTables` (tag 8) plus legacy `DefineBits` (tag 6) reconstruction, with input/output bounds and JPEG dimension validation.
- Legacy DefineBits records that cannot be reconstructed are included in the bitmap manifest's `unsupported_bitmaps` list with their character ID and reason; malformed/duplicate definitions are not silently overwritten.
- The remaining asset gaps are now specifically true per-vertex morph interpolation, embedded font glyph rendering, broader 862-SWF registration, advanced Flash filter/blend parity, and full audio mixing behavior.

### 1 January 2027 — morph ratio rendering and complete original audio catalogue

- Replaced the binary 50% morph endpoint switch with continuous endpoint cross-fading driven by the SWF PlaceObject ratio; the rendered bounds are interpolated between start/end RECTs. This is a bounded raster approximation, not true per-vertex shape interpolation.
- Expanded the audio allow-list from the curated subset to all 140 original MP3 files (5,803,106 source bytes), retaining the existing 8 MiB package ceiling and per-file SHA-256 checks.
- Added on-demand SoundPool loading for audio catalogue entries not in the common startup preload list, avoiding the need to decode the full library at launch.

Source changes only. No tests, Gradle compilation, emulator/device run, or APK build were executed.

