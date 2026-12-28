# Social Wars Offline Core (Rust)

This crate contains the native state, save, catalogue, asset-routing, and local API layer for
an offline Android port of Social Wars. It preserves the old JSON save shape so the Flash
client can continue to read/write its existing map and player structures.

## Modules

- `lib.rs`: validates and migrates old saves, applies resource changes, manages map tuples,
  and writes progress atomically.
- `catalog.rs`: loads the complete item catalogue and applies JSON Patch files in the source
  project's declared order. Both buildings and units remain available to the 1.5.4 client.
- `package.rs`: opens a preserved source-data folder, loads all config patches, creates local
  profiles, and registers bundled NPC and quest villages.
- `storage.rs`: lists, creates, loads, and persists multiple local empire profiles.
- `offline_game.rs`: applies the legacy command batch to local state. It handles construction,
  placement, storage, units in buildings, resources, research, collections, queues, rewards,
  darts, magic, quest/battle result losses, and progression.
- `assets.rs`: safely maps old asset URLs to the packaged asset tree; path traversal and
  symlink escapes are rejected.
- `protocol.rs`: recognises the old dynamic endpoints and parses the command payload format.
- `local_api.rs`: serves the local catalogue/player/command/status endpoints and static assets.
- `local_server.rs`: optional HTTP transport that binds exclusively to `127.0.0.1` and never
  forwards requests to any remote server.

## Source data layout

`GamePackage::open()` expects the root folder of the preserved repository, with:

```text
assets/
config/main.json
config/patch/patches.txt
config/patch/*.json
templates/
villages/initial.json
villages/*.json
villages/quest/*.json
```

The patch order is read from `config/patch/patches.txt`; the current source order includes
`atom_fusion_item`, `unit_patch`, `atom_fusion_items_data`, `atom_fusion_powerup`, and `targets`.
Do not hand-sort the patches or apply them alphabetically.

## Rust startup example

```rust
use std::sync::Arc;
use social_wars_offline_core::{GamePackage, LoopbackServer, SaveStore};

let package = GamePackage::open(&installed_game_data_dir)?;
let saves = SaveStore::open(app_private_data_dir.join("socialwars/saves"))?;
let (profile_id, api) = package.create_api_for_new_profile(
    saves,
    Some("My Empire"),
    unix_time_now(),
)?;
let server = LoopbackServer::start(Arc::new(api))?;
let root_swf_url = server.bootstrap_url(&profile_id)?;

// Keep `server` alive for the full player session. Hand `root_swf_url` to the
// Ruffle Android player and release the server only after the player closes.
```

This is the Rust integration boundary. The Android host still needs to install/extract the
read-only game data into app-private storage, hold the `LoopbackServer` for the player lifetime,
and launch the Ruffle player using the returned URL.

## Offline command scope

The state adapter supports the durable local commands needed by the legacy town/campaign client.
It does not provide remote player accounts, Facebook, live alliances, gifts, auctions, or online
multiplayer. Combat animation and hit resolution are performed by the original SWF client; the
Rust adapter persists the battle/quest result data reported by the client. It does not yet
replace the Flash combat engine with a native Rust simulation.

Unsupported commands are counted and reported in the API response. They are not silently
pretended to have succeeded.

## Runtime caveats

- Ruffle compatibility with Social Wars 1.5.4 remains a release blocker; see
  `android/COMPATIBILITY.md` in the parent directory and Ruffle issue #24594.
- The Ruffle navigator must be restricted to the same loopback origin as the game session;
  blocking raw sockets alone does not block HTTP(S) URLLoader requests. A patch sketch is
  included at `android/ruffle-offline-network.patch`.
- The code has not been compiled or tested in this work session. No APK has been built.
