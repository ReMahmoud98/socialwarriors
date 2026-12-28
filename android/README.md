# Social Wars — Offline Android Port

The goal is a standalone Android version of the preserved Social Wars 1.5.4 game, with local
profiles and saves, bundled campaign/NPC villages, and no Facebook or remote game server.

## Work completed in this source package

- A Rust save compatibility layer for the original eight-field map-item tuples and the legacy
  `0.01a` → `0.02a` save migration.
- A full catalogue loader that reads `config/patch/patches.txt` and applies the declared patches
  in order. Buildings, units, levels, goals, magic, collections, and other original definitions
  are retained for the Flash client.
- A local save manager that creates multiple empire profiles, loads them, and persists updates
  with temporary-file replacement.
- A broad offline command adapter for construction, units, storage, resources, research,
  inventory, collections, rewards, training queues, magic, campaign progress, and battle/quest
  losses.
- A local legacy-API router for game config, player info, command batches, status/sync stubs,
  local quest/NPC data, and original asset URLs. Every own-profile lookup path strips hosted
  avatar/profile URLs so legacy Flash screens cannot trigger external profile-image requests.
- An optional HTTP listener that binds only to `127.0.0.1`, uses a per-session key, caps request
  sizes/concurrency, and never acts as a proxy to another server.
- A source data loader (`GamePackage`) that wires the original catalogue, local saves, local
  neighbours, quest maps, and API together.
- A running-session owner (`OfflineSession`) that keeps the loopback listener alive and exposes
  the exact root SWF URL for the Ruffle player.
- Android integration sources and patch files for first-run asset installation, default local
  empire startup, loopback-only cleartext allowance, and blocking external network fetches. The
  installer rejects traversal, duplicate/case-colliding paths, oversized files/archives, and
  excessive entry counts, overlong/deep paths, and Unicode-normalized/case-colliding names;
  it also requires the manifest, config, and both required SWFs before committing an install.
  Updates use a staging directory and preserve the previous install until the replacement is
  ready, with a synced version marker and recovery of an interrupted swap, including when a partial target directory remains.

The code lives in `offline-core/`. All 63 command names in the legacy server are now recognised
by the Rust command adapter; the debug-only `flash_debug` command is retained for save-state
compatibility and is not exposed as a player action. `ruffle-android-socialwars.patch` wires the
core into the Android host, `ruffle-offline-network.patch` restricts the Ruffle HTTP fetcher to
the active loopback origin, and `tools/package_game_data.py` prepares the immutable in-app asset
archive. The integration expects sibling `socialwarriors/`, `ruffle/`, and `ruffle-android/`
checkouts so the local Ruffle patch is actually used. This is a source integration milestone, not
yet a complete installable Android application.

## Architecture

1. **Game presentation and original animations:** Ruffle Android, using the original
   `SWLoader.swf`, `Basesec_1.5.4.swf`, sprite movies, images, sounds, and fonts.
2. **All durable game logic:** Rust (`offline-core`). It owns player state, resources, map items,
   inventory, rewards, progression, save files, and the local API.
3. **Android platform shell:** a minimal host to install assets, provide app-private storage, and
   open the Rust-provided loopback URL in Ruffle. It must not contain game rules or network logic.
4. **Offline opponents:** the preserved static village and quest JSON files are registered as
   local computer-controlled maps.

## Required source-data footprint

The full repository has about 716.6 MiB of `assets/`, mostly historical client builds. For the
1.5.4 Android target, keep the gameplay asset tree but only these two files in `assets/flash/`:

- `SWLoader.swf`
- `Basesec_1.5.4.swf`

That trims the estimate to about 477 MiB before the Ruffle runtime and app files. See
`ASSET_PLAN.md` for details. An install-time asset pack or equivalent first-run extraction is
recommended; the Android app should treat the extracted tree as read-only.

## Critical compatibility blocker

Ruffle has an open report for Social Wars 1.5.4 that describes the game stopping at
"Loading empire buildings" before requesting building sprite SWFs:
https://github.com/ruffle-rs/ruffle/issues/24594

The strongest current lead is AVM2 first-frame timing for SWFs loaded through
`Loader.load()`. Draft Ruffle PR #25376 addresses this timing and removes the
`addChild at the correct time` stub. Its two core-file changes have been ported to
`ruffle-loader-first-frame-timing.patch` against Ruffle master commit
`7f5e5ae9a3e836332162c618a87abff5f8b6d1aa`. The patch context matches that source revision,
but it has not been compiled or run; the upstream PR remains a draft and its test changes are
not included. The Social Wars blocker is therefore still open pending a runtime reproduction.

A separate AVM2 paused-video issue is tracked at https://github.com/ruffle-rs/ruffle/issues/22710;
its proposed fix https://github.com/ruffle-rs/ruffle/pull/24444 is not confirmed as the cause
of the missing sprite requests.

See `COMPATIBILITY.md`, `RUFFLE_INTEGRATION.md`, `RUFFLE_BLOCKER_ANALYSIS.md`,
`ruffle-loader-first-frame-timing.patch`, `ruffle-avm2-load-trace.patch`,
`ruffle-android-socialwars.patch`, and `ruffle-offline-network.patch` for integration
constraints, the candidate Loader timing fix, diagnostics, and Android host changes. `ruffle-avm2-load-trace.patch` is an optional diagnostic-only patch
for Ruffle; it traces AVM2 Loader/URLLoader entry and dispatch plus SWF/data fetch outcomes without changing game behaviour.

## Build/test status

The source changes and candidate Ruffle patches are committed directly to `main`. No tests,
CI, emulator runs, Gradle builds, Rust builds, or APK builds were run. The Loader timing patch
was statically checked against the pinned Ruffle source revision, but has not been compiled or
exercised in Social Wars. No new branch was created.

## Licensing

The preservation launcher source identifies itself as GPL-3.0. The original Social Wars movies,
images, sounds, and other game assets may have separate rights. Any redistribution of a public
APK must respect the rights that apply to those assets.
